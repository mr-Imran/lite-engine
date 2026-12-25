//! What the user has written.

use super::*;
use lite_draw::sign;

fn title(on: &Canvas, v: &View) -> f32 {
    let title = v.widget.title.trim();
    if title.is_empty() {
        return 14.0;
    }
    v.text(on, title, left(STRONG), (PAD, 14.0, v.inner(), 20.0), v.colour);
    40.0
}

pub(super) fn note(on: &Canvas, v: &View, _: &mut Life) {
    v.card(on);
    if v.widget.text.trim().is_empty() && v.widget.title.trim().is_empty() {
        return v.hint(on, sign::EDIT, "Empty note", "Write it in Lite Engine, under Widgets.");
    }
    let y = title(on, v);
    let how = left(if v.format == Format::Large { letters(16.0, 400) } else { BODY });
    v.shaded(how, (PAD, y, v.inner(), v.h - y - 12.0), v.ink, |spot, ink| on.words(&v.widget.text, how, spot, ink));
}

pub(super) fn tasks(on: &Canvas, v: &View, _: &mut Life) {
    const LINE: f32 = 26.0;
    v.card(on);
    let tasks = &v.widget.tasks;
    if tasks.is_empty() {
        return v.hint(on, sign::CHECK, "Nothing to do", "Add tasks in Lite Engine, under Widgets.");
    }
    let top = title(on, v);
    let fit = ((v.h - top - 10.0) / LINE) as usize;
    // If not all have a place, the last line says how many more there are.
    let shown = if tasks.len() > fit { fit - 1 } else { tasks.len() };
    for (index, task) in tasks.iter().take(shown).enumerate() {
        let y = top + LINE * index as f32;
        let mark = (PAD + 8.0, y + LINE / 2.0);
        if task.done {
            on.dot(mark, 8.0, v.colour);
            on.sign(sign::CHECK, 10.0, (mark.0 - 8.0, mark.1 - 8.0, 16.0, 16.0), v.palette.on_accent);
        } else {
            on.ring(mark, 7.25, 1.5, v.soft);
        }
        let spot = (PAD + 26.0, y, v.inner() - 26.0, LINE);
        v.text(on, &task.text, left(BODY), spot, if task.done { v.soft } else { v.ink });
        if task.done {
            let long = on.wide(&task.text, left(BODY)).min(spot.2);
            on.line((spot.0, mark.1 + 1.0), (spot.0 + long, mark.1 + 1.0), 1.0, v.soft);
        }
    }
    if shown < tasks.len() {
        let more = Short::of(format_args!("{} more", tasks.len() - shown));
        v.text(on, &more, left(LABEL), (PAD + 26.0, top + LINE * shown as f32, v.inner(), LINE), v.soft);
    }
}
