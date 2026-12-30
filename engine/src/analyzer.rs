//! The virtual logic analyzer: records changes of up to 8 nets as events.
//! All times are virtual (simulated) nanoseconds, never measurements of
//! real hardware.
//!
//! One event per channel and instant is kept: the value after all delta
//! cycles. Zero-width glitches are therefore not recorded.
use crate::circuit::PROBES;
use crate::logic::{Bits, mask};
use crate::sim::Observer;

pub const CHANNELS: usize = PROBES;
pub const EVENTS: usize = 2048;
/// Events kept from before the trigger in a single capture.
pub const PRETRIGGER: usize = EVENTS / 4;
/// No net on a channel.
pub const OFF: u16 = 0xffff;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Record always; the oldest events make room for new ones.
    #[default]
    Continuous,
    /// Wait for the trigger, then record until the buffer is full.
    Single,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Condition {
    #[default]
    None,
    Rising,
    Falling,
    Either,
    /// The channel's value equals `Trigger::values[channel]`.
    Level,
    /// Every channel in `Trigger::care` equals its value.
    Pattern,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trigger {
    pub on: Condition,
    pub channel: u8,
    pub values: [u16; CHANNELS],
    pub care: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Waiting for the trigger.
    #[default]
    Armed,
    Recording,
    /// Single capture complete.
    Full,
    /// Held by the user.
    Frozen,
}

/// Results of [`Analyzer::measure`], in ns of virtual time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    /// Rising edge to rising edge, around the asked time.
    pub period: Option<u64>,
    /// How long that period was high.
    pub high: Option<u64>,
    pub rising: u32,
    pub falling: u32,
}

impl Measure {
    /// Frequency in millihertz.
    pub fn millihertz(&self) -> Option<u64> {
        self.period.filter(|&p| p > 0).map(|p| 1_000_000_000_000 / p)
    }
    /// Duty cycle in tenths of a percent.
    pub fn duty(&self) -> Option<u16> {
        let p = self.period.filter(|&p| p > 0)?;
        Some((self.high? * 1000 / p) as u16)
    }
}

pub struct Analyzer {
    /// Net and width of each channel.
    pub nets: [u16; CHANNELS],
    pub widths: [u8; CHANNELS],
    pub mode: Mode,
    pub trigger: Trigger,
    pub state: State,
    /// When the trigger last fired.
    pub fired: Option<u64>,
    /// Events lost because the buffer was full.
    pub dropped: u32,
    /// The capture covers `begin..=end`.
    begin: u64,
    end: u64,
    /// Channel values at `begin`, and at `end`.
    base: [Bits; CHANNELS],
    last: [Bits; CHANNELS],
    /// Values before the instant being recorded, for edge triggers.
    settled: [Bits; CHANNELS],
    unsettled: bool,
    matched: bool,
    // Ring of events, split into columns to avoid padding: 10 B each.
    first: usize,
    len: usize,
    low: [u32; EVENTS],
    /// Time bits 32..45, then the channel.
    high: [u16; EVENTS],
    v: [u16; EVENTS],
    u: [u16; EVENTS],
}

impl Analyzer {
    pub const fn new() -> Self {
        const ZERO: [Bits; CHANNELS] = [Bits::ZERO; CHANNELS];
        Self {
            nets: [0; CHANNELS],
            widths: [0; CHANNELS],
            mode: Mode::Continuous,
            trigger: Trigger { on: Condition::None, channel: 0, values: [0; CHANNELS], care: 0 },
            state: State::Armed,
            fired: None,
            dropped: 0,
            begin: 0,
            end: 0,
            base: ZERO,
            last: ZERO,
            settled: ZERO,
            unsettled: false,
            matched: false,
            first: 0,
            len: 0,
            low: [0; EVENTS],
            high: [0; EVENTS],
            v: [0; EVENTS],
            u: [0; EVENTS],
        }
    }

    /// A width of 0 switches a channel off.
    pub fn on(&self, ch: usize) -> bool {
        self.widths[ch] != 0
    }

    /// Start a new capture at `now`; `value` gives the present net values.
    pub fn start(&mut self, now: u64, value: impl Fn(u16) -> Bits) {
        for ch in 0..CHANNELS {
            self.base[ch] = if self.on(ch) { value(self.nets[ch]).trim(self.widths[ch]) } else { Bits::ZERO };
        }
        self.last = self.base;
        self.settled = self.base;
        self.unsettled = false;
        self.matched = false;
        (self.begin, self.end) = (now, now);
        (self.first, self.len) = (0, 0);
        self.dropped = 0;
        self.fired = None;
        self.state = if self.mode == Mode::Single && self.trigger.on != Condition::None { State::Armed } else { State::Recording };
    }

    fn active(&self) -> bool {
        matches!(self.state, State::Armed | State::Recording)
    }

    /// Everything up to `now` has been simulated.
    pub fn advance(&mut self, now: u64) {
        if self.active() {
            self.settle();
        }
        if self.active() {
            self.end = self.end.max(now);
        }
    }

    /// The instant `end` is over: evaluate the trigger on its final values.
    fn settle(&mut self) {
        if !core::mem::take(&mut self.unsettled) {
            return;
        }
        let t = &self.trigger;
        let ch = t.channel as usize % CHANNELS;
        let (was, is) = (self.settled[ch].lane(0), self.last[ch].lane(0));
        let equal = |ch: usize| self.on(ch) && self.last[ch] == Bits::known(t.values[ch] & mask(self.widths[ch]));
        let rising = was.char() == b'0' && is.char() == b'1';
        let falling = was.char() == b'1' && is.char() == b'0';
        let level = match t.on {
            Condition::Level => equal(ch),
            Condition::Pattern => t.care != 0 && (0..CHANNELS).all(|ch| t.care >> ch & 1 == 0 || equal(ch)),
            _ => false,
        };
        let hit = match t.on {
            Condition::None => false,
            Condition::Rising => rising,
            Condition::Falling => falling,
            Condition::Either => rising || falling,
            // Fires when the condition becomes true.
            Condition::Level | Condition::Pattern => level && !self.matched,
        };
        self.matched = level;
        self.settled = self.last;
        if hit && (self.mode == Mode::Continuous || self.fired.is_none()) {
            self.fired = Some(self.end);
            self.state = State::Recording;
        }
    }

    fn slot(&self, i: usize) -> usize {
        (self.first + i) % EVENTS
    }
    fn get(&self, i: usize) -> (u64, usize, Bits) {
        let s = self.slot(i);
        let high = self.high[s];
        let t = self.low[s] as u64 | ((high & 0x1fff) as u64) << 32;
        (t, (high >> 13) as usize, Bits { v: self.v[s], u: self.u[s] })
    }
    fn set(&mut self, i: usize, (t, ch, b): (u64, usize, Bits)) {
        let s = self.slot(i);
        self.low[s] = t as u32;
        self.high[s] = (t >> 32) as u16 & 0x1fff | (ch as u16) << 13;
        (self.v[s], self.u[s]) = (b.v, b.u);
    }

    fn drop_oldest(&mut self) {
        let (t, ch, b) = self.get(0);
        self.base[ch] = b;
        self.begin = t;
        self.first = self.slot(1);
        self.len -= 1;
        self.dropped = self.dropped.saturating_add(1);
    }

    fn push(&mut self, time: u64, ch: usize, value: Bits) {
        // Another value in the same instant replaces the earlier one.
        let mut i = self.len;
        while i > 0 {
            let (t, c, _) = self.get(i - 1);
            if t != time {
                break;
            }
            i -= 1;
            if c == ch {
                if value == self.settled[ch] {
                    // Back to the value before: no event at all.
                    for k in i..self.len - 1 {
                        let e = self.get(k + 1);
                        self.set(k, e);
                    }
                    self.len -= 1;
                } else {
                    self.set(i, (time, ch, value));
                }
                self.last[ch] = value;
                return;
            }
        }
        if value == self.last[ch] {
            return;
        }
        let room = if self.state == State::Armed { PRETRIGGER } else { EVENTS };
        while self.len >= room {
            if self.mode == Mode::Single && self.state == State::Recording {
                self.state = State::Full;
                return;
            }
            self.drop_oldest();
        }
        self.set(self.len, (time, ch, value));
        self.len += 1;
        self.last[ch] = value;
    }

    // ------------------------------------------------------------- queries

    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// The recorded span.
    pub fn span(&self) -> (u64, u64) {
        (self.begin, self.end)
    }
    pub fn base(&self, ch: usize) -> Bits {
        self.base[ch]
    }
    /// All events in time order: time, channel, new value.
    pub fn events(&self) -> impl Iterator<Item = (u64, usize, Bits)> + '_ {
        (0..self.len).map(|i| self.get(i))
    }
    /// Changes of one channel.
    pub fn changes(&self, ch: usize) -> impl Iterator<Item = (u64, Bits)> + '_ {
        self.events().filter(move |e| e.1 == ch).map(|e| (e.0, e.2))
    }
    /// First event at or after `t` (binary search).
    pub fn seek(&self, t: u64) -> usize {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.get(mid).0 < t { lo = mid + 1 } else { hi = mid }
        }
        lo
    }
    pub fn event(&self, i: usize) -> Option<(u64, usize, Bits)> {
        (i < self.len).then(|| self.get(i))
    }
    /// None outside the recorded span.
    pub fn value_at(&self, ch: usize, t: u64) -> Option<Bits> {
        if !(self.begin..=self.end).contains(&t) {
            return None;
        }
        Some(self.changes(ch).take_while(|e| e.0 <= t).last().map_or(self.base[ch], |e| e.1))
    }
    /// The next (or previous) change of a channel, for cursor jumps.
    pub fn next_change(&self, ch: usize, t: u64) -> Option<u64> {
        self.changes(ch).map(|e| e.0).find(|&x| x > t)
    }
    pub fn previous_change(&self, ch: usize, t: u64) -> Option<u64> {
        self.changes(ch).map(|e| e.0).take_while(|&x| x < t).last()
    }

    /// Edges, period and pulse width of lane 0 within `from..=to`. The period
    /// is the last complete one that starts at or before `at`, or else the
    /// first complete one after it.
    pub fn measure(&self, ch: usize, from: u64, to: u64, at: u64) -> Measure {
        let mut m = Measure::default();
        let mut level = self.base[ch].lane(0).char();
        let (mut rise, mut fall) = (None, None);
        for (t, b) in self.changes(ch).take_while(|e| e.0 <= to) {
            let next = b.lane(0).char();
            let was = core::mem::replace(&mut level, next);
            if t < from {
                continue;
            }
            match (was, next) {
                (b'0', b'1') => {
                    m.rising += 1;
                    if let Some(start) = rise.replace(t)
                        && (m.period.is_none() || start <= at)
                    {
                        m.period = Some(t - start);
                        m.high = fall.map(|f: u64| f - start);
                    }
                    fall = None;
                }
                (b'1', b'0') => {
                    m.falling += 1;
                    fall = Some(t);
                }
                // Through X or Z: no measurable period across it.
                _ if was != next && !(b"01".contains(&was) && b"01".contains(&next)) => rise = None,
                _ => {}
            }
        }
        m
    }

    /// Propagation delay: from the last change of `a` at or before `at` to
    /// the first change of `b` not before it.
    pub fn delay(&self, a: usize, b: usize, at: u64) -> Option<u64> {
        let start = self.changes(a).map(|e| e.0).take_while(|&t| t <= at).last()?;
        self.changes(b).map(|e| e.0).find(|&t| t >= start).map(|t| t - start)
    }
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Observer for Analyzer {
    fn change(&mut self, time: u64, net: u16, value: Bits) {
        if !self.active() {
            return;
        }
        if time > self.end {
            self.settle();
            self.end = time;
        }
        for ch in 0..CHANNELS {
            if self.on(ch) && self.nets[ch] == net && self.active() {
                self.push(time, ch, value.trim(self.widths[ch]));
                self.unsettled = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(mode: Mode, trigger: Trigger) -> Box<Analyzer> {
        let mut a = Box::new(Analyzer::new());
        a.nets = [0, 1, 2, 3, 4, 5, 6, 7];
        a.widths = [1, 1, 8, 0, 0, 0, 0, 0];
        a.mode = mode;
        a.trigger = trigger;
        a.start(0, |_| Bits::ZERO);
        a
    }

    #[test]
    fn measures_a_clock() {
        let mut a = capture(Mode::Continuous, Trigger::default());
        for i in 0..10u64 {
            a.change(100 + i * 100, 0, Bits::known(1));
            a.change(107 + i * 100, 1, Bits::known(i as u16 & 1 ^ 1));
            a.change(130 + i * 100, 0, Bits::ZERO);
        }
        a.advance(1100);
        let m = a.measure(0, 0, 1100, 500);
        assert_eq!((m.period, m.high, m.rising, m.falling), (Some(100), Some(30), 10, 10));
        assert_eq!((m.millihertz(), m.duty()), (Some(10_000_000_000), Some(300)));
        assert_eq!(a.delay(0, 1, 500), Some(7));
        assert_eq!(a.value_at(0, 520).unwrap().char(), b'1');
        assert_eq!(a.value_at(0, 5000), None);
        assert_eq!((a.next_change(0, 500), a.previous_change(0, 500)), (Some(530), Some(430)));
    }

    #[test]
    fn same_instant_keeps_the_settled_value() {
        let mut a = capture(Mode::Continuous, Trigger { on: Condition::Rising, ..Default::default() });
        a.change(10, 0, Bits::known(1));
        a.change(10, 2, Bits::known(7));
        a.change(10, 0, Bits::ZERO);
        a.change(10, 2, Bits::known(9));
        a.advance(20);
        assert_eq!(a.events().collect::<Vec<_>>(), [(10, 2, Bits::known(9))]);
        assert_eq!(a.fired, None, "a zero-width pulse is no edge");
    }

    #[test]
    fn full_buffer() {
        let mut a = capture(Mode::Continuous, Trigger::default());
        for i in 1..=3000u64 {
            a.change(i, 0, Bits::known(i as u16 & 1));
        }
        a.advance(3000);
        assert_eq!((a.len(), a.dropped, a.span()), (EVENTS, 952, (952, 3000)));
        assert_eq!(a.value_at(0, 952).unwrap(), Bits::ZERO);
        assert_eq!(a.seek(953), 0);

        let trigger = Trigger { on: Condition::Level, channel: 2, values: [0, 0, 42, 0, 0, 0, 0, 0], care: 0 };
        let mut a = capture(Mode::Single, trigger);
        for i in 1..=9000u64 {
            a.change(i, 2, Bits::known((i / 100) as u16));
            a.change(i, 0, Bits::known(i as u16 & 1));
        }
        assert_eq!((a.state, a.fired, a.len()), (State::Full, Some(4200), EVENTS));
        assert!(a.span().0 < 4200 && a.span().0 > 3600, "{:?}", a.span());
    }

    #[test]
    fn pattern_trigger() {
        let trigger = Trigger { on: Condition::Pattern, channel: 0, values: [1, 0, 3, 0, 0, 0, 0, 0], care: 0b101 };
        let mut a = capture(Mode::Single, trigger);
        a.change(5, 2, Bits::known(3));
        a.change(8, 0, Bits::X);
        a.change(9, 0, Bits::known(1));
        a.advance(10);
        assert_eq!(a.fired, Some(9));
    }

    #[test]
    fn late_times_survive_packing() {
        let mut a = capture(Mode::Continuous, Trigger::default());
        let t = crate::sim::MAX_TIME;
        a.change(t, 2, Bits::known(0xab));
        assert_eq!(a.event(0), Some((t, 2, Bits::known(0xab))));
    }
}
