use winapi::shared::minwindef::DWORD;
use winapi::um::processthreadsapi::{GetCurrentProcess, SetProcessInformation};

const POWER_THROTTLING_CLASS: u32 = 4;
const THROTTLING_VERSION: DWORD = 1;
const EXECUTION_SPEED: DWORD = 1;

#[repr(C)]
struct ThrottlingState {
    version: DWORD,
    control: DWORD,
    state: DWORD,
}

pub fn keep_full_speed() -> bool {
    let mut full_speed = ThrottlingState { version: THROTTLING_VERSION, control: EXECUTION_SPEED, state: 0 };
    unsafe { SetProcessInformation(GetCurrentProcess(), POWER_THROTTLING_CLASS, (&raw mut full_speed).cast(), size_of::<ThrottlingState>() as DWORD) != 0 }
}
