//! Editing with undo. Every change goes through [`Editor`]'s slot writers,
//! which journal the old and new contents, so any operation is undone
//! exactly, whatever it did.
use crate::circuit::{COMPS, Circuit, Comp, Point, SHEETS, WIRES, WORDS, Wire};
use crate::kind::Kind;
use crate::sim::{DESIGN_PINS, Sim};

/// Slot changes kept for undo.
pub const JOURNAL: usize = 256;
/// ROM words per journal record.
const CHUNK: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Comp(Comp),
    Wire(Wire),
    Words([u16; CHUNK]),
}

impl Slot {
    const NIL: Self = Self::Comp(Comp::EMPTY);
}

#[derive(Clone, Copy)]
struct Record {
    /// Operations are numbered; one undo takes back all records of one.
    op: u16,
    index: u16,
    old: Slot,
    new: Slot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// No free component slot.
    Components,
    /// No free wire slot.
    Wires,
    /// No free ROM space.
    Words,
    /// Off the sheet.
    Outside,
    /// The operation would connect or cut nets it should not touch.
    Nets,
    /// A subcircuit may not contain itself.
    Recursion,
    /// More slots than one undo step can hold.
    TooLarge,
}

pub struct Editor {
    ring: [Record; JOURNAL],
    /// Records `start..end` are undoable, `end..top` redoable (ring order).
    start: usize,
    end: usize,
    top: usize,
    op: u16,
    /// The current operation did not fit; it will be taken back.
    overflow: bool,
    revision_before: u32,
    /// Counts committed changes; compare with a saved value for "modified".
    pub revision: u32,
    /// Older steps were dropped because the journal is full.
    pub lost: bool,
    before: [u16; DESIGN_PINS],
}

impl Editor {
    pub const fn new() -> Self {
        const R: Record = Record { op: 0, index: 0, old: Slot::NIL, new: Slot::NIL };
        Self { ring: [R; JOURNAL], start: 0, end: 0, top: 0, op: 0, overflow: false, revision_before: 0, revision: 0, lost: false, before: [0; DESIGN_PINS] }
    }

    /// Forget the history (after loading another circuit).
    pub fn clear(&mut self) {
        (self.start, self.end, self.top) = (0, 0, 0);
        self.overflow = false;
        self.lost = false;
        self.revision = 0;
    }

    /// Start an operation: the changes that follow are undone together.
    pub fn begin(&mut self) {
        self.op = self.op.wrapping_add(1);
        self.top = self.end;
        self.overflow = false;
        self.revision_before = self.revision;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Finish an operation: on any failure everything is as before.
    fn end<T>(&mut self, c: &mut Circuit, r: Result<T, EditError>) -> Result<T, EditError> {
        let r = if self.overflow { Err(EditError::TooLarge) } else { r };
        if r.is_err() {
            if self.end > self.start && self.ring[(self.end - 1) % JOURNAL].op == self.op {
                self.undo(c);
            }
            self.top = self.end;
            self.revision = self.revision_before;
        }
        r
    }

    fn write(c: &mut Circuit, index: usize, s: &Slot) {
        match s {
            Slot::Comp(v) => c.comps[index] = *v,
            Slot::Wire(v) => c.wires[index] = *v,
            Slot::Words(v) => c.words[index * CHUNK..][..CHUNK].copy_from_slice(v),
        }
    }

    fn change(&mut self, c: &mut Circuit, index: usize, old: Slot, new: Slot) {
        if old == new || self.overflow {
            return;
        }
        if self.end - self.start == JOURNAL {
            if self.ring[self.start % JOURNAL].op == self.op {
                self.overflow = true;
                return;
            }
            // Drop the oldest operation whole.
            let op = self.ring[self.start % JOURNAL].op;
            while self.start < self.end && self.ring[self.start % JOURNAL].op == op {
                self.start += 1;
            }
            self.lost = true;
        }
        Self::write(c, index, &new);
        self.ring[self.end % JOURNAL] = Record { op: self.op, index: index as u16, old, new };
        self.end += 1;
        self.top = self.end;
    }

    pub fn set_comp(&mut self, c: &mut Circuit, i: usize, v: Comp) {
        self.change(c, i, Slot::Comp(c.comps[i]), Slot::Comp(v));
        let ports = |k: Kind| matches!(k, Kind::InPort | Kind::OutPort | Kind::None);
        if ports(v.kind) {
            c.refresh_ports();
        }
    }
    pub fn set_wire(&mut self, c: &mut Circuit, i: usize, v: Wire) {
        self.change(c, i, Slot::Wire(c.wires[i]), Slot::Wire(v));
    }
    pub fn set_word(&mut self, c: &mut Circuit, i: usize, v: u16) {
        if i >= WORDS {
            return;
        }
        let k = i / CHUNK;
        let mut old = [0; CHUNK];
        old.copy_from_slice(&c.words[k * CHUNK..][..CHUNK]);
        let mut new = old;
        new[i % CHUNK] = v;
        self.change(c, k, Slot::Words(old), Slot::Words(new));
    }

    pub fn can_undo(&self) -> bool {
        self.end > self.start
    }
    pub fn can_redo(&self) -> bool {
        self.top > self.end
    }
    /// Undoable records in use.
    pub fn depth(&self) -> usize {
        self.end - self.start
    }

    pub fn undo(&mut self, c: &mut Circuit) -> bool {
        if !self.can_undo() {
            return false;
        }
        let op = self.ring[(self.end - 1) % JOURNAL].op;
        while self.end > self.start && self.ring[(self.end - 1) % JOURNAL].op == op {
            self.end -= 1;
            let r = &self.ring[self.end % JOURNAL];
            Self::write(c, r.index as usize, &r.old);
        }
        self.finish(c);
        true
    }
    pub fn redo(&mut self, c: &mut Circuit) -> bool {
        if !self.can_redo() {
            return false;
        }
        let op = self.ring[self.end % JOURNAL].op;
        while self.end < self.top && self.ring[self.end % JOURNAL].op == op {
            let r = &self.ring[self.end % JOURNAL];
            Self::write(c, r.index as usize, &r.new);
            self.end += 1;
        }
        self.finish(c);
        true
    }
    fn finish(&mut self, c: &mut Circuit) {
        c.refresh_ports();
        self.revision = self.revision.wrapping_add(1);
    }
    // ---------------------------------------------------------- operations
    // Each is one undo step and changes nothing when it fails.

    /// Place a component. A ROM gets its own words, copied from `v` if the
    /// source ROM still exists.
    pub fn add(&mut self, c: &mut Circuit, v: Comp) -> Result<usize, EditError> {
        self.begin();
        let r = self.insert(c, v);
        self.end(c, r)
    }

    fn insert(&mut self, c: &mut Circuit, mut v: Comp) -> Result<usize, EditError> {
        v.sanitize();
        if !c.fits(&v) {
            return Err(EditError::Outside);
        }
        if v.kind == Kind::Sub && reaches(c, v.n, v.sheet) {
            return Err(EditError::Recursion);
        }
        let slot = c.comps.iter().position(|k| !k.is_some()).ok_or(EditError::Components)?;
        if v.kind == Kind::Rom {
            let size = 1 << v.n;
            let from = c.rom_range(&v);
            let base = c.find_words(size, usize::MAX).ok_or(EditError::Words)?;
            for k in 0..size {
                // The source may be a deleted ROM whose words overlap the
                // new place: copy away from the overlap.
                let i = if base > from.start { size - 1 - k } else { k };
                let w = if i < from.len() { c.words[from.start + i] } else { 0 };
                self.set_word(c, base + i, w);
            }
            v.data = base as u32;
        }
        // A probe left from a deleted component must not adopt the new one.
        for p in c.probes.iter_mut().filter(|p| p.comp as usize == slot + 1) {
            p.comp = 0;
        }
        self.set_comp(c, slot, v);
        Ok(slot)
    }

    /// Change the parameters of a placed component.
    pub fn update(&mut self, c: &mut Circuit, i: usize, mut v: Comp) -> Result<(), EditError> {
        v.sanitize();
        if !c.fits(&v) {
            return Err(EditError::Outside);
        }
        if v.kind == Kind::Sub && reaches(c, v.n, v.sheet) {
            return Err(EditError::Recursion);
        }
        self.begin();
        if v.kind == Kind::Rom && v.n > c.comps[i].n {
            // Growing: move to a free run if the old place is too small.
            let old = c.rom_range(&c.comps[i]);
            let Some(base) = c.find_words(1 << v.n, i) else { return self.end(c, Err(EditError::Words)) };
            for k in (0..1usize << v.n).rev() {
                let w = if k < old.len() { c.words[old.start + k] } else { 0 };
                self.set_word(c, base + k, w);
            }
            v.data = base as u32;
        }
        self.set_comp(c, i, v);
        self.end(c, Ok(()))
    }

    /// Would a wire along `o` that ends at `e` join something `o` only crosses?
    fn joins(c: &Circuit, o: &Wire, e: Point) -> bool {
        !o.ends_at(e) && c.wires_on(o.sheet).any(|(_, k)| k.horizontal() != o.horizontal() && k.covers(e) && !k.ends_at(e))
    }

    /// Draw one straight wire. Overlaps with collinear wires are fine: they
    /// are the same net.
    fn draw(&mut self, c: &mut Circuit, w: Wire) -> Result<(), EditError> {
        let [a, b] = w.ends();
        if c.wires_on(w.sheet).any(|(_, o)| o.covers(a) && o.covers(b) && !Self::joins(c, o, a) && !Self::joins(c, o, b)) {
            return Ok(());
        }
        let slot = c.wires.iter().position(|o| !o.used()).ok_or(EditError::Wires)?;
        self.set_wire(c, slot, w);
        Ok(())
    }

    /// Draw a path through `points` (each step horizontal or vertical).
    pub fn wire(&mut self, c: &mut Circuit, sheet: u8, points: &[Point]) -> Result<(), EditError> {
        self.begin();
        let r = points.windows(2).filter_map(|p| Wire::new(sheet, p[0], p[1])).try_for_each(|w| self.draw(c, w));
        self.tidy(c, sheet);
        self.end(c, r)
    }

    /// Connect the wires crossing at a point by splitting them there; if they
    /// are already split there, rejoin the straight ones (removes the dot).
    pub fn junction(&mut self, c: &mut Circuit, sheet: u8, at: Point) -> Result<bool, EditError> {
        self.begin();
        let mut split = false;
        for i in 0..WIRES {
            let w = c.wires[i];
            if w.sheet != sheet || !w.covers(at) || w.ends_at(at) {
                continue;
            }
            split = true;
            let [a, b] = w.ends();
            let (Some(first), Some(second)) = (Wire::new(sheet, a, at), Wire::new(sheet, at, b)) else { continue };
            let Some(slot) = c.wires.iter().position(|o| !o.used()) else { return self.end(c, Err(EditError::Wires)) };
            self.set_wire(c, i, first);
            self.set_wire(c, slot, second);
        }
        if !split && c.pin_under(sheet, at).is_none() {
            self.merge_at(c, sheet, at, true);
            self.merge_at(c, sheet, at, false);
        }
        self.end(c, Ok(split))
    }

    /// Join two collinear wires that meet end to end at `at`.
    fn merge_at(&mut self, c: &mut Circuit, sheet: u8, at: Point, horizontal: bool) -> bool {
        let mut found = [usize::MAX; 2];
        let mut n = 0;
        for (i, w) in c.wires_on(sheet) {
            if w.ends_at(at) && w.horizontal() == horizontal {
                if n < 2 {
                    found[n] = i;
                }
                n += 1;
            }
        }
        if n != 2 {
            return false;
        }
        let (a, b) = (c.wires[found[0]], c.wires[found[1]]);
        let w = Wire { sheet, x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) };
        self.set_wire(c, found[0], w);
        self.set_wire(c, found[1], Wire::EMPTY);
        true
    }

    /// Of the wires this operation changed, remove those lying entirely on
    /// others and join straight runs, without changing what is connected.
    fn tidy(&mut self, c: &mut Circuit, sheet: u8) {
        let end = self.end;
        for r in (self.start..end).rev() {
            let r = self.ring[r % JOURNAL];
            if r.op != self.op {
                break;
            }
            let (Slot::Wire(_), i) = (r.new, r.index as usize) else { continue };
            let w = c.wires[i];
            if w.sheet != sheet || !w.used() {
                continue;
            }
            let [a, b] = w.ends();
            // On equal wires the later slot goes.
            let hidden = |j: usize, o: &Wire| {
                j != i
                    && o.sheet == sheet
                    && o.covers(a)
                    && o.covers(b)
                    && (j < i || *o != w)
                    && !Self::joins(c, o, a)
                    && !Self::joins(c, o, b)
            };
            if c.wires.iter().enumerate().any(|(j, o)| hidden(j, o)) {
                self.set_wire(c, i, Wire::EMPTY);
                continue;
            }
            for at in [a, b] {
                // Only a plain continuation: exactly two ends, no pin, and no
                // wire passing through (merging would undo a junction).
                let touching = c.wires_on(sheet).filter(|(_, o)| o.covers(at)).count();
                if touching == 2 && c.pin_under(sheet, at).is_none() && self.merge_at(c, sheet, at, w.horizontal()) {
                    break;
                }
            }
        }
    }

    pub fn delete_wire(&mut self, c: &mut Circuit, i: usize) {
        self.begin();
        self.set_wire(c, i, Wire::EMPTY);
    }

    /// Delete the selected components and wires; other wires stay. More than
    /// the journal holds is deleted too, but clears the history (`lost`).
    pub fn delete(&mut self, c: &mut Circuit, sel: &Selection) {
        self.begin();
        if sel.count() > JOURNAL {
            (self.start, self.end, self.top) = (0, 0, 0);
            self.lost = true;
            for i in (0..COMPS).filter(|&i| sel.comp(i)) {
                c.comps[i] = Comp::EMPTY;
            }
            for i in (0..WIRES).filter(|&i| sel.wire(i)) {
                c.wires[i] = Wire::EMPTY;
            }
            c.refresh_ports();
            return;
        }
        for i in 0..COMPS {
            if sel.comp(i) && c.comps[i].is_some() {
                self.set_comp(c, i, Comp::EMPTY);
            }
        }
        for i in 0..WIRES {
            if sel.wire(i) && c.wires[i].used() {
                self.set_wire(c, i, Wire::EMPTY);
            }
        }
    }

    /// Move, turn or mirror the selection. Wires attached to a moved pin are
    /// stretched, slid or get a corner, so nets keep exactly their pins; if
    /// every way would short or cut something, nothing changes.
    pub fn transform(&mut self, c: &mut Circuit, sim: &mut Sim, sel: &Selection, how: Transform) -> Result<(), EditError> {
        let Some(sheet) = sel.sheet(c) else { return Ok(()) };
        let area = sel.bounds(c).unwrap_or((0, 0, 0, 0));
        let mut result = Err(EditError::Nets);
        for route in [Route::Slide, Route::AcrossFirst, Route::DownFirst] {
            let whole = self.remember(c, sim, sel, sheet)?;
            self.begin();
            let r = self.apply(c, &whole, how, area, sheet, route);
            self.tidy(c, sheet);
            let kept = r.is_ok() && !self.overflow && self.same_nets(c, sim);
            result = self.end(c, if kept { Ok(()) } else { r.and(Err(EditError::Nets)) });
            if !matches!(result, Err(EditError::Nets)) {
                break;
            }
        }
        result
    }

    /// Note which pins of the sheet share a net now. Returns what moves as
    /// it is: the selected components, all wires of nets that connect only
    /// them, and selected wires that lead to no other component.
    fn remember(&mut self, c: &Circuit, sim: &mut Sim, sel: &Selection, sheet: u8) -> Result<Selection, EditError> {
        sim.trace(c).map_err(|_| EditError::Nets)?;
        const WORDS32: usize = (WIRES + DESIGN_PINS).div_ceil(32);
        let (mut inside, mut outside) = ([0u32; WORDS32], [0u32; WORDS32]);
        self.before.fill(ELSEWHERE);
        let mut pin = 0;
        for (i, k) in c.used() {
            for _ in 0..c.pin_count(k) {
                if k.sheet == sheet {
                    let net = sim.node_net(pin);
                    self.before[pin] = net;
                    let side = if sel.comp(i) { &mut inside } else { &mut outside };
                    side[net as usize / 32] |= 1 << (net % 32);
                }
                pin += 1;
            }
        }
        let mut whole = *sel;
        for (i, _) in c.wires_on(sheet) {
            let net = sim.wire_node(i) as usize;
            let on = |set: &[u32]| set[net / 32] >> (net % 32) & 1 != 0;
            // Wires that lead outside follow their pins instead.
            if sel.wire(i) != (!on(&outside) && (sel.wire(i) || on(&inside))) {
                whole.toggle_wire(i);
            }
        }
        if whole.is_empty() { Err(EditError::Nets) } else { Ok(whole) }
    }

    /// Is every pin of the sheet still with the same pins as before?
    fn same_nets(&self, c: &Circuit, sim: &mut Sim) -> bool {
        if sim.trace(c).is_err() {
            return false;
        }
        (0..DESIGN_PINS).filter(|&p| self.before[p] != ELSEWHERE).all(|p| {
            // The first pin that shared the net or shares it now must do both.
            let (old, new) = (self.before[p], sim.node_net(p));
            let first = (0..p).find(|&q| self.before[q] != ELSEWHERE && (self.before[q] == old || sim.node_net(q) == new));
            first.is_none_or(|q| self.before[q] == old && sim.node_net(q) == new)
        })
    }

    fn apply(
        &mut self,
        c: &mut Circuit,
        sel: &Selection,
        how: Transform,
        area: (u8, u8, u8, u8),
        sheet: u8,
        route: Route,
    ) -> Result<(), EditError> {
        for i in (0..WIRES).filter(|&i| sel.wire(i)) {
            let w = c.wires[i];
            if w.used() {
                let [a, b] = w.ends();
                let (a, b) = (how.point(a, area).ok_or(EditError::Outside)?, how.point(b, area).ok_or(EditError::Outside)?);
                self.set_wire(c, i, Wire::new(sheet, a, b).unwrap_or(Wire::EMPTY));
            }
        }
        // Furthest along the movement first, so that a pin never arrives
        // where another selected pin has yet to leave.
        let ahead = |(x, y): Point| match how {
            Transform::Move(dx, dy) => x as i16 * dx.signum() + y as i16 * dy.signum(),
            _ => 0,
        };
        let mut left = *sel;
        loop {
            let next = c.used().filter(|&(i, _)| left.comp(i)).max_by_key(|(_, k)| ahead((k.x, k.y))).map(|(i, k)| (i, *k));
            let Some((i, old)) = next else { return Ok(()) };
            left.toggle_comp(i);
            let new = how.comp(c, &old, area).ok_or(EditError::Outside)?;
            if !c.fits(&new) {
                return Err(EditError::Outside);
            }
            let mut pins = [((0u8, 0u8), (0u8, 0u8)); 32];
            let pins = &mut pins[..c.pin_count(&old).min(32)];
            for (k, p) in pins.iter_mut().enumerate() {
                *p = (c.pin_at(&old, k), c.pin_at(&new, k));
            }
            pins.sort_unstable_by_key(|p| core::cmp::Reverse(ahead(p.0)));
            self.set_comp(c, i, new);
            for &(p, q) in pins.iter().filter(|(p, q)| p != q) {
                self.follow(c, sel, sheet, p, q, route)?;
            }
        }
    }

    /// Bring the unselected wires that ended (or passed) at `p` to `q`.
    fn follow(&mut self, c: &mut Circuit, sel: &Selection, sheet: u8, p: Point, q: Point, route: Route) -> Result<(), EditError> {
        let two = |c: &Circuit, but: usize, p: Point| {
            let mut at = c.wires_on(sheet).filter(|&(i, w)| i != but && !sel.wire(i) && w.covers(p)).map(|(i, w)| (i, *w));
            (at.next(), at.next().is_some())
        };
        let (first, more) = two(c, usize::MAX, p);
        // A fixed pin that sat directly on the moved one needs a wire too.
        let pin_left = c.on_sheet(sheet).any(|(i, k)| !sel.comp(i) && (0..c.pin_count(k)).any(|j| c.pin_at(k, j) == p));
        if first.is_none() && !pin_left {
            return Ok(());
        }
        if let Some((i, w)) = first
            && !more
            && !pin_left
            && w.ends_at(p)
        {
            let [a, b] = w.ends();
            let far = if a == p { b } else { a };
            // Where the far end goes when the wire moves sideways as a whole.
            let slid = if w.horizontal() { (far.0, q.1) } else { (q.0, far.1) };
            let turned = if w.horizontal() { (far.0 > p.0) != (far.0 > q.0) } else { (far.1 > p.1) != (far.1 > q.1) };
            if slid == far && (!turned || far == q) {
                self.set_wire(c, i, Wire::new(sheet, far, q).unwrap_or(Wire::EMPTY));
                return Ok(());
            }
            if route == Route::Slide && slid != far && !turned {
                self.set_wire(c, i, Wire::new(sheet, slid, q).unwrap_or(Wire::EMPTY));
                // A plain corner at the far end moves along its other wire.
                let (corner, more) = two(c, i, far);
                if let Some((j, o)) = corner
                    && !more
                    && o.ends_at(far)
                    && o.horizontal() != w.horizontal()
                    && c.pin_under(sheet, far).is_none()
                {
                    let [a, b] = o.ends();
                    self.set_wire(c, j, Wire::new(sheet, if a == far { b } else { a }, slid).unwrap_or(Wire::EMPTY));
                    return Ok(());
                }
                return Wire::new(sheet, far, slid).map_or(Ok(()), |w| self.draw(c, w));
            }
        }
        let corner = if route == Route::DownFirst { (p.0, q.1) } else { (q.0, p.1) };
        for w in [Wire::new(sheet, p, corner), Wire::new(sheet, corner, q)].into_iter().flatten() {
            self.draw(c, w)?;
        }
        Ok(())
    }

    /// Paste a copy of `clip` with its top-left at `at`; returns the copies.
    pub fn paste(&mut self, c: &mut Circuit, clip: &Clip, sheet: u8, at: Point) -> Result<Selection, EditError> {
        self.begin();
        let r = self.put_clip(c, clip, sheet, at);
        self.end(c, r)
    }
    fn put_clip(&mut self, c: &mut Circuit, clip: &Clip, sheet: u8, at: Point) -> Result<Selection, EditError> {
        let mut sel = Selection::new();
        for k in &clip.comps[..clip.comp_count] {
            let x = at.0.checked_add(k.x).ok_or(EditError::Outside)?;
            let y = at.1.checked_add(k.y).ok_or(EditError::Outside)?;
            let i = self.insert(c, Comp { x, y, sheet, ..*k })?;
            sel.add_comp(i);
        }
        for w in &clip.wires[..clip.wire_count] {
            let shift = |p: Point| Some((at.0.checked_add(p.0)?, at.1.checked_add(p.1)?));
            let [a, b] = w.ends();
            let (a, b) = (shift(a).ok_or(EditError::Outside)?, shift(b).ok_or(EditError::Outside)?);
            let slot = c.wires.iter().position(|o| !o.used()).ok_or(EditError::Wires)?;
            self.set_wire(c, slot, Wire::new(sheet, a, b).unwrap_or(Wire::EMPTY));
            sel.add_wire(slot);
        }
        Ok(sel)
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

/// Would a Sub of sheet `from` placed on sheet `target` contain itself?
pub fn reaches(c: &Circuit, from: u8, target: u8) -> bool {
    let mut open = 1u16 << (from as usize % SHEETS);
    let mut done = 0u16;
    while open & !done != 0 {
        let s = (open & !done).trailing_zeros() as u8;
        done |= 1 << s;
        for (_, k) in c.on_sheet(s).filter(|(_, k)| k.kind == Kind::Sub) {
            open |= 1 << (k.n as usize % SHEETS);
        }
    }
    done >> (target as usize % SHEETS) & 1 != 0
}

/// How a wire follows its pin.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    /// Shift the whole segment sideways, bending at its far end.
    Slide,
    AcrossFirst,
    DownFirst,
}

/// Mark in `Editor::before`: not a pin of the edited sheet.
const ELSEWHERE: u16 = 0xffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Move(i16, i16),
    /// A quarter turn clockwise about the selection.
    Turn,
    /// Left-right.
    Mirror,
}

impl Transform {
    fn point(self, (x, y): Point, (x0, y0, x1, y1): (u8, u8, u8, u8)) -> Option<Point> {
        let (x, y) = (x as i16, y as i16);
        let (x0, y0, x1, y1) = (x0 as i16, y0 as i16, x1 as i16, y1 as i16);
        let (x, y) = match self {
            Self::Move(dx, dy) => (x + dx, y + dy),
            Self::Turn => (x0 + (y1 - y), y0 + (x - x0)),
            Self::Mirror => (x0 + x1 - x, y),
        };
        Some((u8::try_from(x).ok()?, u8::try_from(y).ok()?))
    }
    fn comp(self, c: &Circuit, k: &Comp, area: (u8, u8, u8, u8)) -> Option<Comp> {
        let (w, h) = c.size(k);
        let a = self.point((k.x, k.y), area)?;
        let b = self.point((k.x.checked_add(w)?, k.y.checked_add(h)?), area)?;
        let orient = match self {
            Self::Move(..) => k.orient,
            Self::Turn => (k.orient & 4) | ((k.orient + 1) & 3),
            // Mirroring after a turn of r equals mirroring first, then -r.
            Self::Mirror => (k.orient ^ 4) & 4 | (4 - (k.orient & 3)) & 3,
        };
        Some(Comp { x: a.0.min(b.0), y: a.1.min(b.1), orient, ..*k })
    }
}

/// Selected component and wire slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    comps: [u32; COMPS / 32],
    wires: [u32; WIRES / 32],
}

impl Selection {
    pub const fn new() -> Self {
        Self { comps: [0; COMPS / 32], wires: [0; WIRES / 32] }
    }
    pub fn comp(&self, i: usize) -> bool {
        self.comps[i / 32] >> (i % 32) & 1 != 0
    }
    pub fn wire(&self, i: usize) -> bool {
        self.wires[i / 32] >> (i % 32) & 1 != 0
    }
    pub fn add_comp(&mut self, i: usize) {
        self.comps[i / 32] |= 1 << (i % 32);
    }
    pub fn add_wire(&mut self, i: usize) {
        self.wires[i / 32] |= 1 << (i % 32);
    }
    pub fn toggle_comp(&mut self, i: usize) {
        self.comps[i / 32] ^= 1 << (i % 32);
    }
    pub fn toggle_wire(&mut self, i: usize) {
        self.wires[i / 32] ^= 1 << (i % 32);
    }
    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }
    pub fn count(&self) -> usize {
        self.comps.iter().chain(&self.wires).map(|w| w.count_ones() as usize).sum()
    }
    pub fn first_comp(&self) -> Option<usize> {
        (0..COMPS).find(|&i| self.comp(i))
    }
    /// Everything that lies entirely inside a rectangle.
    pub fn area(c: &Circuit, sheet: u8, a: Point, b: Point) -> Self {
        let (x0, y0, x1, y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        let mut s = Self::new();
        for (i, k) in c.on_sheet(sheet) {
            let (w, h) = c.size(k);
            if k.x >= x0 && k.y >= y0 && k.x.saturating_add(w) <= x1 && k.y.saturating_add(h) <= y1 {
                s.add_comp(i);
            }
        }
        for (i, w) in c.wires_on(sheet) {
            if w.x0 >= x0 && w.y0 >= y0 && w.x1 <= x1 && w.y1 <= y1 {
                s.add_wire(i);
            }
        }
        s
    }
    fn sheet(&self, c: &Circuit) -> Option<u8> {
        let comp = c.used().find(|&(i, _)| self.comp(i)).map(|(_, k)| k.sheet);
        comp.or_else(|| c.wires.iter().enumerate().find(|(i, w)| self.wire(*i) && w.used()).map(|(_, w)| w.sheet))
    }
    pub fn bounds(&self, c: &Circuit) -> Option<(u8, u8, u8, u8)> {
        let comps = c.used().filter(|&(i, _)| self.comp(i)).map(|(_, k)| {
            let (w, h) = c.size(k);
            (k.x, k.y, k.x.saturating_add(w), k.y.saturating_add(h))
        });
        let wires = c.wires.iter().enumerate().filter(|(i, w)| self.wire(*i) && w.used()).map(|(_, w)| (w.x0, w.y0, w.x1, w.y1));
        comps.chain(wires).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }
}

impl Default for Selection {
    fn default() -> Self {
        Self::new()
    }
}

pub const CLIP_COMPS: usize = 48;
pub const CLIP_WIRES: usize = 128;

/// Copied parts, relative to their top-left corner.
pub struct Clip {
    comps: [Comp; CLIP_COMPS],
    wires: [Wire; CLIP_WIRES],
    comp_count: usize,
    wire_count: usize,
}

impl Clip {
    pub const fn new() -> Self {
        Self { comps: [Comp::EMPTY; CLIP_COMPS], wires: [Wire::EMPTY; CLIP_WIRES], comp_count: 0, wire_count: 0 }
    }
    pub fn is_empty(&self) -> bool {
        self.comp_count + self.wire_count == 0
    }
    pub fn comps(&self) -> &[Comp] {
        &self.comps[..self.comp_count]
    }
    pub fn wires(&self) -> &[Wire] {
        &self.wires[..self.wire_count]
    }
    /// False (and unchanged) if the selection is too large.
    pub fn copy(&mut self, c: &Circuit, sel: &Selection) -> bool {
        let Some((x0, y0, ..)) = sel.bounds(c) else { return false };
        let comps = c.used().filter(|&(i, _)| sel.comp(i));
        let wires = c.wires.iter().enumerate().filter(|(i, w)| sel.wire(*i) && w.used());
        if comps.clone().count() > CLIP_COMPS || wires.clone().count() > CLIP_WIRES {
            return false;
        }
        (self.comp_count, self.wire_count) = (0, 0);
        for (_, k) in comps {
            self.comps[self.comp_count] = Comp { x: k.x - x0, y: k.y - y0, ..*k };
            self.comp_count += 1;
        }
        for (_, w) in wires {
            self.wires[self.wire_count] = Wire { sheet: 0, x0: w.x0 - x0, y0: w.y0 - y0, x1: w.x1 - x0, y1: w.y1 - y0 };
            self.wire_count += 1;
        }
        true
    }
}

impl Default for Clip {
    fn default() -> Self {
        Self::new()
    }
}
