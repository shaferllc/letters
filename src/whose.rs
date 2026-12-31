//! Which mailbox is being looked at, on one line however many there are: the fullest first, each with its
//! color, and the rest behind a button. Over a list, a thin bar shows how much of it is whose.

use rune::{El, PopupItem, PopupMenu, Tx, el, icon, row, text};

use crate::app::App;
use crate::theme::{Theme, font, icons};

/// How much room there is beside a name for its dot, its count and its edges.
const AROUND: f32 = 30.0;
const LETTER: f32 = 6.5;
const MORE: f32 = 64.0;

pub struct Whose<'a> {
    /// What each one's key starts with.
    pub id: &'static str,
    /// Room across, in points.
    pub room: f32,
    pub all: String,
    pub now: Option<&'a str>,
    /// The mailboxes, and how many each has.
    pub each: Vec<(String, usize)>,
    /// Whether one has something new to read.
    pub news: fn(&App, Option<&str>) -> bool,
    pub pick: fn(&mut App, Option<String>, &mut Tx),
}

/// Which ones fit on the line, by where they are in the list, and which don't. The one that's picked always does.
fn fit(names: &[(String, usize)], now: Option<usize>, room: f32) -> (Vec<usize>, Vec<usize>) {
    let wide = |i: usize| AROUND + names[i].0.chars().count() as f32 * LETTER + if names[i].1 > 0 { names[i].1.to_string().len() as f32 * 7.0 + 5.0 } else { 0.0 };
    // Empty ones say nothing, so they're under the button when there are many.
    let few = names.len() <= 3;
    let mut left: Vec<usize> = (0..names.len()).filter(|i| few || names[*i].1 > 0 || now == Some(*i)).collect();
    left.sort_by_key(|i| std::cmp::Reverse(names[*i].1));
    let whole = left.len() == names.len() && left.iter().map(|i| wide(*i)).sum::<f32>() <= room;
    let mut room = if whole { room } else { room - MORE - now.map_or(0.0, wide) };
    let shown: Vec<usize> = left.into_iter().filter(|i| {
        if now == Some(*i) {
            return true;
        }
        room -= wide(*i);
        room >= 0.0
    }).collect();
    let rest = (0..names.len()).filter(|i| !shown.contains(i)).collect();
    (shown, rest)
}

fn cut(name: &str) -> String {
    if name.chars().count() <= 20 { name.into() } else { name.chars().take(19).chain(['…']).collect() }
}

pub fn line(app: &App, t: &Theme, w: Whose) -> El {
    let names: Vec<(String, usize)> = w.each.iter().map(|(e, n)| (cut(&app.short(e)), *n)).collect();
    let now = w.now.and_then(|e| w.each.iter().position(|(x, _)| x == e));
    let all = 17.0 + w.all.chars().count() as f32 * LETTER;
    let (shown, rest) = fit(&names, now, w.room - all);
    let (id, pick, news) = (w.id, w.pick, w.news);
    let one = |name: &str, n: usize, email: Option<String>| {
        let on = w.now == email.as_deref();
        let e = row().key(format!("{id}-{}", email.as_deref().unwrap_or("all"))).role("tab").checked(on).focus_selected(on)
            .label(if n > 0 { format!("{name}, {n}") } else { name.to_string() }).help(email.clone().unwrap_or_default()).focusable(true)
            .h(26.0).px(8.0).gap(6.0).items_center().radius(13.0).press(t.press)
            .children(email.as_ref().map(|a| el().size(7.0, 7.0).radius(3.5).fill(app.color_of(a))))
            .child(text(name.to_string()).font(font(12.5, if on { 650.0 } else { 500.0 })).color(if on { t.accent } else { t.text }))
            .children((n > 0).then(|| text(n.to_string()).font(font(11.5, 400.0)).color(if on { t.accent } else { t.soft })))
            .children(news(app, email.as_deref()).then(|| icon(&icons::ASK, 11.0).color(t.accent)))
            .on_press(move |s: &mut App, tx: &mut Tx| pick(s, email.clone(), tx));
        if on { e.fill(crate::pages::tint(t)) } else { e.hover(t.hover) }
    };
    let more = (!rest.is_empty()).then(|| {
        let menu: Vec<(String, String, bool)> = rest.iter().map(|i| {
            let (e, n) = &w.each[*i];
            (e.clone(), if *n > 0 { format!("{} ({n})", app.short(e)) } else { app.short(e) }, *n > 0)
        }).collect();
        let anchor = format!("{id}-more");
        let some = menu.iter().filter(|x| x.2).count();
        let name = if some > 0 { format!("{some} more") } else { "More".into() };
        row().key(anchor.clone()).role("button").label(format!("{} other mailboxes", rest.len())).focusable(true).h(26.0).pl(8.0).pr(6.0).gap(3.0).items_center().radius(13.0).hover(t.hover).press(t.press)
            .child(text(name).font(font(12.5, 500.0)).color(t.soft))
            .child(icon(&icons::DOWN, 11.0).color(t.soft))
            .on_press(move |_: &mut App, tx: &mut Tx| {
                // The ones with something in them, then the empty ones.
                let add = |m: PopupMenu, some: bool| menu.iter().filter(|x| x.2 == some).fold(m, |m, (e, name, _)| m.item(PopupItem::new(e.clone(), name.clone())));
                let m = add(PopupMenu::new(), true);
                let m = if menu.iter().any(|x| x.2) && menu.iter().any(|x| !x.2) { m.separator() } else { m };
                tx.popup_menu(add(m, false), anchor.as_str(), move |s: &mut App, picked, tx| {
                    if let Some(e) = picked {
                        pick(s, Some(e.into()), tx);
                    }
                });
            })
    });
    row().key(format!("{id}-mailboxes")).role("tablist").focus_group().w_full().gap(1.0).items_center()
        .child(one(&w.all, 0, None))
        .children(shown.iter().map(|i| one(&names[*i].0, names[*i].1, Some(w.each[*i].0.clone()))))
        .children(more)
}

/// How much is whose, as one bar. Only worth it when it's shared.
pub fn bar(app: &App, t: &Theme, each: &[(String, usize)], now: Option<&str>) -> Option<El> {
    let mut some: Vec<&(String, usize)> = each.iter().filter(|(_, n)| *n > 0).collect();
    some.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    (some.len() > 1).then(|| {
        row().w_full().h(4.0).gap(2.0).a11y_hidden().children(some.into_iter().map(|(e, n)| {
            let faint = now.is_some_and(|x| x != e);
            el().grow(*n as f32).flex_basis(0.0).min_w(4.0).h_full().radius(2.0).fill(if faint { t.edge } else { app.color_of(e) })
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &[(&str, usize)]) -> Vec<(String, usize)> {
        all.iter().map(|(n, c)| ((*n).to_string(), *c)).collect()
    }

    #[test]
    fn the_fullest_fit_and_the_rest_wait_behind_the_button() {
        let all = names(&[("Gmail", 41), ("example.com", 143), ("a@b.test", 0), ("long-place.test", 12), ("c.test", 1), ("d.test", 0)]);
        let (shown, rest) = fit(&all, None, 300.0);
        assert_eq!(shown, [1, 0]);
        assert_eq!(rest, [2, 3, 4, 5]);
        // The one that's picked is there even when it's empty.
        let (shown, _) = fit(&all, Some(2), 300.0);
        assert!(shown.contains(&2) && shown.contains(&1));
        // A few are all shown, empty or not.
        assert_eq!(fit(&names(&[("Gmail", 2), ("iCloud", 0)]), None, 300.0).1.len(), 0);
    }
}
