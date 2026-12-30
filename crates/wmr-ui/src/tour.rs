//! Where the parts of a page are, so that a tutorial can point at them.

use eframe::egui::{Context, Id, InnerResponse, Rect, Response};

fn id(name: &str) -> Id {
    Id::unique(("tour", name))
}

/// Notes where a part is drawn in this frame.
pub fn put(ctx: &Context, name: &str, r: Rect) {
    let now = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(id(name), (now, r)));
}

/// Where a part is, if it is on the page now.
pub fn find(ctx: &Context, name: &str) -> Option<Rect> {
    let now = ctx.cumulative_frame_nr();
    let (at, r) = ctx.data(|d| d.get_temp::<(u64, Rect)>(id(name)))?;
    (at + 1 >= now && r.is_positive()).then_some(r)
}

pub trait Mark: Sized {
    fn mark(self, name: &str) -> Self;
}

impl Mark for Response {
    fn mark(self, name: &str) -> Self {
        put(&self.ctx, name, self.rect);
        self
    }
}

impl<R> Mark for InnerResponse<R> {
    fn mark(self, name: &str) -> Self {
        put(&self.response.ctx, name, self.response.rect);
        self
    }
}
