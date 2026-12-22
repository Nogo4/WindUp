/// Wall-clock time and date, as shown to the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LocalTime {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub year: u16,
    /// 1 is January.
    pub month: u8,
    pub day: u8,
    /// 0 is Sunday.
    pub weekday: u8,
}
