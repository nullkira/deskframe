use crate::platform::{self, WindowError};
use std::{
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateWaitableTimerExW,
        SetWaitableTimer, TIMER_ALL_ACCESS,
    },
};

pub fn overlay_fps(limit: u32, refresh_hz: u32) -> u32 {
    if limit == 0 {
        refresh_hz
    } else {
        limit.min(refresh_hz)
    }
}

pub struct FrameTimer {
    handle: HANDLE,
    deadline: Option<(Instant, Duration)>,
}
impl FrameTimer {
    pub fn new() -> Result<Self, WindowError> {
        // SAFETY: Both calls create unnamed, non-inheritable, auto-reset timers.
        let mut handle = unsafe {
            CreateWaitableTimerExW(
                null(),
                null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS,
            )
        };
        if handle.is_null() {
            // SAFETY: A standard waitable timer supports Windows versions without the high-resolution flag.
            handle = unsafe { CreateWaitableTimerExW(null(), null(), 0, TIMER_ALL_ACCESS) };
            if handle.is_null() {
                return Err(platform::error("CreateWaitableTimerExW"));
            }
            tracing::debug!("Using a standard waitable frame timer");
        }
        Ok(Self {
            handle,
            deadline: None,
        })
    }

    pub fn handle(&self) -> HANDLE {
        self.handle
    }

    pub fn arm(&mut self, fps: u32) -> Result<(), WindowError> {
        let interval = Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps.max(1))));
        let now = Instant::now();
        let deadline = self
            .deadline
            .filter(|&(deadline, previous)| previous == interval && deadline > now)
            .map_or(now, |(deadline, _)| deadline);
        self.deadline = Some((deadline, interval));
        let delay = deadline.saturating_duration_since(Instant::now());
        let due = -(delay.as_nanos().div_ceil(100).max(1) as i64);
        // SAFETY: The relative due time is valid for this owned timer. A zero period arms it once.
        if unsafe { SetWaitableTimer(self.handle, &due, 0, None, null(), 0) } == 0 {
            return Err(platform::error("SetWaitableTimer (frame)"));
        }
        Ok(())
    }

    pub fn begin_frame(&mut self) {
        if let Some((deadline, interval)) = self.deadline {
            let now = Instant::now();
            let next = deadline + interval;
            // Keep phase through small wake-up delays. Skip catch-up frames after a late wake.
            self.deadline = Some((
                if next < now + interval / 2 {
                    now + interval
                } else {
                    next
                },
                interval,
            ));
        }
    }

    pub fn reset(&mut self) {
        // SAFETY: This instance owns the timer. A signaled wake is ignored if paint was canceled.
        unsafe { CancelWaitableTimer(self.handle) };
        self.deadline = None;
    }
}
impl Drop for FrameTimer {
    fn drop(&mut self) {
        // SAFETY: The handle is owned by this instance.
        unsafe { CloseHandle(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_follows_display_or_lower_user_limit() {
        assert_eq!(overlay_fps(0, 144), 144);
        assert_eq!(overlay_fps(60, 144), 60);
        assert_eq!(overlay_fps(240, 120), 120);
    }
}
