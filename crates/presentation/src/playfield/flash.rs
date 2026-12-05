use std::collections::HashMap;

use arcade_chart::EventId;

#[derive(Default)]
pub(super) struct LongFlashes {
    counts: HashMap<EventId, u8>,
    advance: bool,
    pub active: bool,
}

impl LongFlashes {
    pub fn begin_sample(&mut self, advance: bool) {
        self.advance = advance;
        if advance {
            self.active = false;
        }
    }

    pub fn brightness(&mut self, id: EventId, period: u8) -> f32 {
        // Unity increments FlashCount on renderer updates, independent of chart
        // speed. Pointer hit tests and other readbacks must not advance it.
        if self.advance {
            self.active = true;
            let count = self.counts.entry(id).or_default();
            *count = (*count + 1) % period;
        }
        if self.counts.get(&id) == Some(&0) {
            0.85
        } else {
            1.0
        }
    }
}
