use crate::sync::atomic::Atomic;
use crate::sys::pal::rt::task;
use crate::time::Duration;

pub type Futex = Atomic<Primitive>;
pub type Primitive = u32;
pub type SmallFutex = Atomic<SmallPrimitive>;
pub type SmallPrimitive = u32;

pub fn futex_wait(futex: &Atomic<u32>, expected: u32, timeout: Option<Duration>) -> bool {
    // More nanoseconds than fit into 64 bits are more than 500 years.
    task::wait(futex, expected, timeout.and_then(|t| t.as_nanos().try_into().ok()))
}

#[inline]
pub fn futex_wake(futex: &Atomic<u32>) -> bool {
    task::wake(futex, 1) > 0
}

#[inline]
pub fn futex_wake_all(futex: &Atomic<u32>) {
    task::wake(futex, u32::MAX);
}
