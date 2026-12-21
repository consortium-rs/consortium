// SPDX-License-Identifier: Apache-2.0

//! One outstanding HIL alarm at a time. Only the measured task can advance
//! the trace. IRQs can be intermediate laps, so retain the last before ready.
//! No formatting, logging or calls back into Embassy time in the hooks.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use cortex_m::peripheral::{
    DWT, SCB, SYST,
    scb::{Exception, VectActive},
};

const IDLE: u32 = 0;
const REQUESTED: u32 = 1;
const PROGRAMMED: u32 = 2;
const READY: u32 = 3;
const POLLED: u32 = 4;

static STATE: AtomicU32 = AtomicU32::new(IDLE);
static TASK: AtomicU32 = AtomicU32::new(0);
static PROGRAM: AtomicU32 = AtomicU32::new(0);
static IRQ: AtomicU32 = AtomicU32::new(0);
static IRQ_COUNT: AtomicU32 = AtomicU32::new(0);
static IRQ_LAG: AtomicU32 = AtomicU32::new(0);
static WAKE: AtomicU32 = AtomicU32::new(0);
static RESUME: AtomicU32 = AtomicU32::new(0);
static EXECUTOR: AtomicU32 = AtomicU32::new(0);
static QUEUE_DONE: AtomicU32 = AtomicU32::new(0);
static REARM_DONE: AtomicU32 = AtomicU32::new(0);
static IRQ_TAIL: AtomicU32 = AtomicU32::new(0);
static POLL_START: AtomicU32 = AtomicU32::new(0);
static EXTRA_IRQ: AtomicU32 = AtomicU32::new(0);
static VIA_IRQ: AtomicU32 = AtomicU32::new(0);

/// Called in the measured task before constructing its relative timer.
pub async fn begin() {
    let id = core::future::poll_fn(|cx| {
        core::task::Poll::Ready(embassy_executor::raw::task_from_waker(cx.waker()).id())
    })
    .await;
    TASK.store(id, Relaxed);
    IRQ_COUNT.store(0, Relaxed);
    VIA_IRQ.store(0, Relaxed);
    EXTRA_IRQ.store(0, Relaxed);
    QUEUE_DONE.store(0, Relaxed);
    REARM_DONE.store(0, Relaxed);
    IRQ_TAIL.store(0, Relaxed);
    POLL_START.store(0, Relaxed);
    STATE.store(REQUESTED, core::sync::atomic::Ordering::Release);
}

#[unsafe(no_mangle)]
fn __consortium_alarm_programmed(waker: &core::task::Waker) {
    if STATE.load(Relaxed) != REQUESTED {
        return;
    }
    let now = DWT::cycle_count();
    if embassy_executor::raw::task_from_waker(waker).id() == TASK.load(Relaxed) {
        PROGRAM.store(now, Relaxed);
        STATE.store(PROGRAMMED, Relaxed);
    }
}

#[unsafe(no_mangle)]
fn __consortium_reload_irq() {
    let state = STATE.load(Relaxed);
    if state == READY {
        EXTRA_IRQ.fetch_add(1, Relaxed);
    }
    if state != PROGRAMMED {
        return;
    }
    let now = DWT::cycle_count();
    // CYCCNT may stop in sleep. Also sample the live down-counter before
    // reprogramming. Neither register consumes COUNTFLAG (reading CSR does).
    let current = SYST::get_current();
    let lap = SYST::get_reload() + 1;
    IRQ.store(now, Relaxed);
    IRQ_LAG.store(
        if current == 0 {
            0
        } else {
            lap.wrapping_sub(current)
        },
        Relaxed,
    );
    IRQ_COUNT.store(IRQ_COUNT.load(Relaxed) + 1, Relaxed);
}

// Embassy calls ready at enqueue, before pending the executor, and exec
// immediately before polling the task (before Timer::poll checks time).
#[unsafe(no_mangle)]
fn _embassy_trace_task_ready_begin(executor: u32, task: u32) {
    let state = STATE.load(Relaxed);
    if !matches!(state, REQUESTED | PROGRAMMED) || task != TASK.load(Relaxed) {
        return;
    }
    WAKE.store(DWT::cycle_count(), Relaxed);
    EXECUTOR.store(executor, Relaxed);
    // An already-due timer may wake inline during registration.
    if state == PROGRAMMED
        && matches!(
            SCB::vect_active(),
            VectActive::Exception(Exception::SysTick)
        )
    {
        VIA_IRQ.store(1, Relaxed);
    }
    STATE.store(READY, Relaxed);
}

#[unsafe(no_mangle)]
fn _embassy_trace_task_exec_begin(_: u32, task: u32) {
    if STATE.load(Relaxed) == READY && task == TASK.load(Relaxed) {
        RESUME.store(DWT::cycle_count(), Relaxed);
        STATE.store(POLLED, core::sync::atomic::Ordering::Release);
    }
}

#[unsafe(no_mangle)]
fn _embassy_trace_poll_start(executor: u32) {
    if STATE.load(Relaxed) == READY && EXECUTOR.load(Relaxed) == executor {
        POLL_START.store(DWT::cycle_count(), Relaxed);
    }
}

// Capture only the handler that actually woke this task. Subsequent
// interrupts while the task is runnable must not overwrite its timeline.
#[unsafe(no_mangle)]
fn __consortium_queue_done() {
    if STATE.load(Relaxed) == READY && VIA_IRQ.load(Relaxed) != 0 && QUEUE_DONE.load(Relaxed) == 0 {
        QUEUE_DONE.store(DWT::cycle_count(), Relaxed);
    }
}

#[unsafe(no_mangle)]
fn __consortium_rearm_done() {
    if STATE.load(Relaxed) == READY && VIA_IRQ.load(Relaxed) != 0 && REARM_DONE.load(Relaxed) == 0 {
        REARM_DONE.store(DWT::cycle_count(), Relaxed);
    }
}

#[unsafe(no_mangle)]
fn __consortium_irq_tail() {
    // The fast executor can already have run by the time SysTick gets
    // here. A negative tail_to_poll is meaningful in that case.
    if matches!(STATE.load(Relaxed), READY | POLLED)
        && VIA_IRQ.load(Relaxed) != 0
        && IRQ_TAIL.load(Relaxed) == 0
    {
        IRQ_TAIL.store(DWT::cycle_count(), Relaxed);
    }
}

#[unsafe(no_mangle)]
fn _embassy_trace_executor_idle(_: u32) {}
#[unsafe(no_mangle)]
fn _embassy_trace_task_new(_: u32, _: u32) {}
#[unsafe(no_mangle)]
fn _embassy_trace_task_end(_: u32, _: u32) {}
#[unsafe(no_mangle)]
fn _embassy_trace_task_exec_end(_: u32, _: u32) {}

/// Emit only after the timed section. At 400 MHz, 400 cycles = 1 us.
/// Deltas remain valid across a CYCCNT wrap. Do not infer wall time in WFI.
pub fn report(stage: &'static str, us: u64) {
    let state = STATE.swap(IDLE, core::sync::atomic::Ordering::Acquire);
    if state != POLLED {
        defmt::info!(
            "HIL DWT {=str} after_us={=u64} incomplete state={=u32}",
            stage,
            us,
            state
        );
        return;
    }
    let wake = WAKE.load(Relaxed);
    let resume = RESUME.load(Relaxed);
    let count = IRQ_COUNT.load(Relaxed);
    if VIA_IRQ.load(Relaxed) == 0 || count == 0 {
        defmt::info!(
            "HIL DWT {=str} after_us={=u64} no matching SysTick wake={=u32} resume={=u32} wake_to_resume={=u32}",
            stage,
            us,
            wake,
            resume,
            resume.wrapping_sub(wake)
        );
        return;
    }
    let queue = QUEUE_DONE.load(Relaxed);
    let rearm = REARM_DONE.load(Relaxed);
    let tail = IRQ_TAIL.load(Relaxed);
    let poll = POLL_START.load(Relaxed);
    if [queue, rearm, tail, poll].contains(&0) {
        defmt::info!(
            "HIL DWT split {=str} after_us={=u64} incomplete queue={=u32} rearm={=u32} tail={=u32} poll={=u32}",
            stage,
            us,
            queue,
            rearm,
            tail,
            poll
        );
    } else {
        defmt::info!(
            "HIL DWT split {=str} after_us={=u64} cycles wake_to_queue_end={=u32} queue_end_to_rearm={=u32} rearm_to_tail={=u32} tail_to_poll={=i32} poll_to_resume={=u32} extra_irqs={=u32}",
            stage,
            us,
            queue.wrapping_sub(wake),
            rearm.wrapping_sub(queue),
            tail.wrapping_sub(rearm),
            poll.wrapping_sub(tail) as i32,
            resume.wrapping_sub(poll),
            EXTRA_IRQ.load(Relaxed)
        );
    }
    let program = PROGRAM.load(Relaxed);
    let irq = IRQ.load(Relaxed);
    defmt::info!(
        "HIL DWT {=str} after_us={=u64} cycles program={=u32} irq={=u32} wake={=u32} resume={=u32} irqs={=u32} program_to_irq={=u32} irq_to_wake={=u32} wake_to_resume={=u32} systick_entry_lag={=u32}",
        stage,
        us,
        program,
        irq,
        wake,
        resume,
        count,
        irq.wrapping_sub(program),
        wake.wrapping_sub(irq),
        resume.wrapping_sub(wake),
        IRQ_LAG.load(Relaxed)
    );
}

/// Unscored. Vary the preceding lap while holding the request fixed.
/// Use the observed IRQ count to classify each sample.
pub async fn probes() {
    use embassy_time::{Instant, Timer};

    for prime in [1_000, 12_000, 1_000, 12_000] {
        Timer::after_micros(prime).await;
        begin().await;
        let start = Instant::now();
        Timer::after_micros(5_000).await;
        let took = start.elapsed().as_micros();
        report("pair", 5_000);
        defmt::info!(
            "HIL DWT pair prime_us={=u64} after_us=5000 took_us={=u64}",
            prime,
            took
        );
    }
    memory_cost();
}

static WORD: AtomicU32 = AtomicU32::new(0x1234_5678);

/// Reuse the same instruction addresses even if LLVM unrolls the caller.
#[inline(never)]
fn streams() -> (u32, u32, u32) {
    let (a, b, c, d): (u32, u32, u32, u32);
    // SAFETY: CYCCNT is already enabled. The load stream reads one
    // aligned word in .data with no writers, and does not touch any peripheral or IPC RAM.
    unsafe {
        core::arch::asm!(
            "ldr r2, [r0]",
            "ldr r4, [r0]",
            ".rept 256",
            "adds.n r3, #1",
            ".endr",
            "ldr r5, [r0]",
            ".rept 256",
            "ldr.n r3, [r1]",
            ".endr",
            "ldr r1, [r0]",
            in("r0") core::ptr::addr_of!((*DWT::PTR).cyccnt),
            inlateout("r1") WORD.as_ptr() => d,
            out("r2") a, inout("r3") 0u32 => _,
            out("r4") b, out("r5") c,
            options(nostack, readonly)
        );
    }
    (b.wrapping_sub(a), c.wrapping_sub(b), d.wrapping_sub(c))
}

/// Compare equal-sized Thumb streams in the existing DDR image. Keep
/// interrupts enabled and report the first pass and best of eight repeats.
fn memory_cost() {
    let (_, first_alu, first_loads) = streams();
    let mut baseline = u32::MAX;
    let mut alu = u32::MAX;
    let mut loads = u32::MAX;
    for _ in 0..8 {
        let (pair, reg, mem) = streams();
        baseline = baseline.min(pair);
        alu = alu.min(reg);
        loads = loads.min(mem);
    }
    defmt::info!(
        "HIL DWT DDR text={=u32:#x} data={=u32:#x} cycles read_pair={=u32} first_adds256={=u32} first_loads256={=u32} best_adds256={=u32} best_loads256={=u32}",
        streams as *const () as u32,
        core::ptr::addr_of!(WORD) as u32,
        baseline,
        first_alu,
        first_loads,
        alu,
        loads
    );
}
