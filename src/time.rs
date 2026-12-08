//! Local wall-clock time via libc, so no chrono/tz dependency.

#[derive(Debug, Clone, Copy)]
pub struct LocalTime {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// 0 = Sunday .. 6 = Saturday
    pub weekday: u8,
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

pub fn now_local() -> LocalTime {
    // SAFETY: libc::time/localtime_r with valid pointers.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return LocalTime {
                hour: 0,
                minute: 0,
                second: 0,
                weekday: 0,
                year: 1970,
                month: 1,
                day: 1,
            };
        }
        LocalTime {
            hour: tm.tm_hour as u8,
            minute: tm.tm_min as u8,
            second: tm.tm_sec as u8,
            weekday: tm.tm_wday as u8,
            year: tm.tm_year + 1900,
            month: (tm.tm_mon + 1) as u8,
            day: tm.tm_mday as u8,
        }
    }
}

/// Minutes since midnight.
pub fn minutes_of_day(hour: u8, minute: u8) -> u32 {
    hour as u32 * 60 + minute as u32
}

/// Is `now` inside the blanking window [off, on)? Handles windows that wrap
/// past midnight (e.g. 22:00 -> 08:00).
pub fn in_window(now_min: u32, off_min: u32, on_min: u32) -> bool {
    if off_min == on_min {
        return false;
    }
    if off_min < on_min {
        now_min >= off_min && now_min < on_min
    } else {
        now_min >= off_min || now_min < on_min
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_wraps_midnight() {
        let off = minutes_of_day(22, 0);
        let on = minutes_of_day(8, 0);
        assert!(in_window(minutes_of_day(23, 0), off, on));
        assert!(in_window(minutes_of_day(3, 0), off, on));
        assert!(in_window(minutes_of_day(7, 59), off, on));
        assert!(!in_window(minutes_of_day(8, 0), off, on));
        assert!(!in_window(minutes_of_day(12, 0), off, on));
        assert!(!in_window(minutes_of_day(21, 59), off, on));
    }

    #[test]
    fn window_same_day() {
        let off = minutes_of_day(1, 0);
        let on = minutes_of_day(5, 0);
        assert!(in_window(minutes_of_day(2, 0), off, on));
        assert!(!in_window(minutes_of_day(0, 30), off, on));
    }

    #[test]
    fn empty_window() {
        let m = minutes_of_day(12, 0);
        assert!(!in_window(m, m, m));
    }
}
