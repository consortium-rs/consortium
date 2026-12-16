use consortium_core::ipc::IpcSafe;

#[derive(IpcSafe)]
struct Bad {
    value: Option<usize>,
}

fn main() {}
