//! Presses the buttons of the proposal panel with real pointer movement (after resizing the window too).

use egui::{Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use postword::{App, sample_document};
use pw_core::{DeleteGuard, Edit, EditKind};

fn app_with_proposals(n: usize) -> App {
    postword::lang::set("ja");
    let mut app = App::new(sample_document(), None);
    app.set_autosave_root(None);
    let (session, ai) = app.session_and_ai();
    let rev = session.doc().rev();
    let ids: Vec<_> = session.doc().blocks().iter().map(|b| b.id.clone()).collect();
    for (i, id) in ids.iter().take(n).enumerate() {
        let edits = vec![Edit::block(id.clone(), EditKind::Replace, format!("書き換えた文 {i}"))];
        ai.queue.propose(session, ai.policy, DeleteGuard::default(), "AI#1", rev, edits, "言い回し", "読みやすく", 0).unwrap();
    }
    ai.arrived = true;
    app
}

fn harness(app: App, size: Vec2) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.25)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| {
            App::setup_context(ctx);
        })
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run_steps(6);
    h
}

/// The topmost `label` inside the right panel.
fn in_panel(h: &Harness<'static, App>, label: &str, width: f32) -> Rect {
    let mut v: Vec<Rect> = h.query_all_by_label(label).map(|n| n.rect()).filter(|r| r.left() > width - 330.0).collect();
    v.sort_by(|a, b| a.top().total_cmp(&b.top()));
    *v.first().unwrap_or_else(|| panic!("{label} がパネルにない"))
}

/// Moves, presses, waits a little and releases, as a person would.
fn press(h: &mut Harness<'static, App>, r: Rect) {
    let p = r.center();
    h.hover_at(p);
    h.run_steps(2);
    h.drag_at(p);
    h.run_steps(4);
    h.drop_at(p);
    h.run_steps(4);
}

fn check(first: Vec2, then: Vec2, n: usize) {
    let mut h = harness(app_with_proposals(n), first);
    h.set_size(then);
    h.run_steps(4);
    let pending = h.state().ai().queue.pending_count();
    let r = in_panel(&h, "直す", then.x);
    press(&mut h, r);
    assert!(h.state().ai().editing.is_some(), "{then:?} {n}: 直す {r:?}");
    let r = in_panel(&h, "直すのをやめる", then.x);
    press(&mut h, r);
    assert!(h.state().ai().editing.is_none(), "{then:?} {n}: やめる {r:?}");
    let r = in_panel(&h, "承認", then.x);
    press(&mut h, r);
    assert_eq!(h.state().ai().queue.pending_count(), pending - 1, "{then:?} {n}: 承認 {r:?}");
    let r = in_panel(&h, "この提案で入れた変更を戻す", then.x);
    press(&mut h, r);
    assert!(!h.state().ai().queue.proposals().iter().any(|p| p.edits.iter().any(|e| e.state == pw_core::EditState::Accepted)), "{then:?} {n}: 戻す {r:?}");
}

#[test]
fn card_buttons_work_at_any_window_size() {
    let small = Vec2::new(1280.0, 820.0);
    for then in [small, Vec2::new(1536.0, 816.0), Vec2::new(1920.0, 1040.0), Vec2::new(2560.0, 1400.0), Vec2::new(3277.0, 1650.0)] {
        for n in [1, 4, 10] {
            check(small, then, n);
            check(then, then, n);
        }
    }
}

/// A long press is still a click (even when the release is late because drawing is heavy).
#[test]
fn a_slow_click_still_counts() {
    let size = Vec2::new(3277.0, 1650.0);
    let mut h = harness(app_with_proposals(4), size);
    let p = in_panel(&h, "直す", size.x).center();
    h.hover_at(p);
    h.run_steps(2);
    h.drag_at(p);
    h.run_steps(90);
    h.drop_at(p);
    h.run_steps(4);
    assert!(h.state().ai().editing.is_some());
}
