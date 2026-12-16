use consortium_core::ipc::IpcSafe;

#[derive(IpcSafe)]
struct Bad {
    ptr: *const u8,
}

fn main() {}
