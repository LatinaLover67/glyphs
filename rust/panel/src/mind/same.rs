//! Compares these rules with what is known to be right: a question and its answer in every line of tests/rules.txt.
use super::{
    aloud, bars, calls, heard, js, keys, lessons, models, named, pattern, places,
    prefs::Prefs,
    quick,
    request::{self, Known, Target},
    risk, routines, story, sums, talk, timers, ui, undo, view, when,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

struct Test;

impl Known for Test {
    type Thing = places::Place;
    fn find(&mut self, t: &Target) -> Option<places::Place> {
        match t {
            Target::Search { what, on, .. } => places::search_for(what, on),
            Target::Open { what, create, .. } => places::find(what, true, false, *create).or_else(|| self.guess(t)),
        }
    }
    fn guess(&mut self, t: &Target) -> Option<places::Place> {
        let a = places::read_address(&t.name())?;
        Some(places::Place::Web { name: a.host.clone(), url: a.href(), seek: None })
    }
    fn site(&self, thing: &places::Place) -> Option<String> {
        if let places::Place::Web { name, .. } = thing { Some(name.clone()) } else { None }
    }
}

fn give(v: impl Serialize) -> Value {
    serde_json::to_value(v).unwrap_or_else(|e| json!(e.to_string()))
}

/// What went wrong is said by the model's side in other words, so only that it did is told.
fn tried<T: Serialize>(r: Result<T, String>) -> Value {
    r.map_or(json!({"error": true}), give)
}

/// A task, step by step.
fn trace(a: &[Value]) -> Result<Value, String> {
    let mut t = routines::Trace::new(&of::<String>(a, 0)?, &of::<Vec<String>>(a, 1)?);
    for s in of::<Vec<Value>>(a, 2)? {
        if let Some(name) = s["name"].as_str() {
            let touched: Option<routines::Touched> = serde_json::from_value(s["touched"].clone()).map_err(|e| e.to_string())?;
            t.add(&calls::read(name, s["args"].clone())?, touched.as_ref(), s["along"] == true);
        } else {
            t.settled(&serde_json::from_value(s).map_err(|e| e.to_string())?);
        }
    }
    let r = t.result(&of::<String>(a, 3)?, 5);
    let speaks = r.as_ref().map(routines::speaks_for_itself);
    Ok(json!([r, speaks]))
}

/// Each of them has a name of its own, which is never the same twice.
fn moves(all: &[story::Move]) -> Value {
    all.iter().map(|m| json!([m.name, m.args])).collect()
}

fn of<T: DeserializeOwned>(a: &[Value], i: usize) -> Result<T, String> {
    serde_json::from_value(a.get(i).cloned().unwrap_or(Value::Null)).map_err(|e| format!("{i}: {e}"))
}

fn answer(f: &str, a: &[Value]) -> Result<Value, String> {
    let text = || of::<String>(a, 0);
    Ok(match f {
        "parseCombo" => tried(keys::combo(&text()?)),
        "parseSequence" => tried(keys::sequence(&text()?)),
        "formatCombo" => give(keys::name(&of(a, 0)?, &of::<String>(a, 1)?)),
        "words" => give(lessons::words(&text()?)),
        "core" => give(lessons::core(&text()?)),
        "readLesson" => give(lessons::read(&text()?)),
        "learn" => give(lessons::learn(&of::<Vec<_>>(a, 0)?, &of(a, 1)?)),
        "apply" => give(lessons::apply(&text()?, &of::<Vec<_>>(a, 1)?)),
        "sum" => give(sums::sum(&text()?).map(|v| (v, sums::written(v)))),
        "readQuick" => give(quick::read(&text()?, of::<Option<quick::Front>>(a, 1)?.as_ref(), &of::<String>(a, 2)?, of(a, 3)?)),
        "assess" => {
            let input: risk::Input = of(a, 0)?;
            json!([risk::assess(&input), risk::wipes(&input)])
        }
        "isMessaging" => give(risk::is_messaging(&text()?, &of::<String>(a, 1)?)),
        "followSelection" => give(risk::follow(&of::<Vec<_>>(a, 0)?, of(a, 1)?)),
        "readWhen" => {
            let (text, now) = (text()?, of::<i64>(a, 1)?);
            give(when::read(&text, 0).map(|(w, end)| {
                let settle = |morning| when::settle(&w, now, morning).map(|(at, every)| json!([at, every, when::say(at, every.as_ref(), now)]));
                json!([w, js::len(&text[..end]), settle(false), settle(true)])
            }))
        }
        "readTimer" => give(timers::read(&text()?, of(a, 1)?)),
        "timers" => {
            let mut t = timers::Timers::default();
            let mut all = Vec::new();
            for (i, s) in of::<Vec<String>>(a, 0)?.iter().enumerate() {
                let now = of::<i64>(a, 1)? + i as i64 * 1000;
                all.push(json!([t.hear(s, now).map(|a| (a.said, a.id.is_some())), t.due(now + 500).iter().map(|t| t.what.clone()).collect::<Vec<_>>()]));
            }
            json!([all, t.list().iter().map(|t| (t.kind, t.what.clone(), t.at)).collect::<Vec<_>>()])
        }
        "findPlace" => give(places::find(&text()?, of(a, 1)?, of(a, 2)?, of(a, 3)?)),
        "searchFor" => give(places::search_for(&text()?, &of::<String>(a, 1)?)),
        "readAddress" => give(places::read_address(&text()?).map(|a| (a.href(), a.is_harmless()))),
        "siteIn" => give(places::site_in(&text()?)),
        "shows" => give(places::shows(&text()?, &of::<String>(a, 1)?)),
        "bareName" => give(places::bare_name(&text()?)),
        "readRequest" => give(request::read(&text()?, &mut Test, of::<Option<String>>(a, 1)?.as_deref())),
        "searchBar" => {
            let all: Vec<ui::Element> = of(a, 0)?;
            json!([all.iter().map(bars::is_search_bar).collect::<Vec<_>>(), bars::address_in(&all), bars::find(&all, false).map(|f| (f.at, f.on.name, f.button)), bars::find(&all, true).map(|f| f.on.name)])
        }
        "landed" => give(bars::landed(&text()?, &of::<String>(a, 1)?, &of::<String>(a, 2)?)),
        "parseCall" => tried(calls::read(&text()?, a.get(1).cloned().unwrap_or_default())),
        "askOf" => give(routines::ask_of(&text()?)),
        "bare" => give(pattern::bare(&text()?)),
        "vary" => give(pattern::vary(&of(a, 0)?, &of::<String>(a, 1)?)),
        "trace" => trace(a)?,
        "scene" => {
            let (front, elements): (Option<ui::Window>, ui::Elements) = (of(a, 0)?, of(a, 1)?);
            let (control, step): (Option<ui::Element>, routines::Step) = (of(a, 2)?, of(a, 3)?);
            let c = control.as_ref();
            json!([
                routines::scene_at(front.as_ref(), &elements, c),
                routines::count(&elements, c),
                routines::look_of(c),
                routines::fits(&step, c),
                routines::hit(c).map(|e| &e.name),
                routines::find_again(&step, front.as_ref(), &elements, c).map(|(name, args)| json!({"name": name, "args": args})),
            ])
        }
        "readUndo" => give(undo::read(&text()?)),
        "deedOf" => {
            let call = calls::read(&text()?, a.get(1).cloned().unwrap_or_default())?;
            give(undo::deed_of(&call, of::<Option<routines::Touched>>(a, 2)?.as_ref(), of(a, 3)?))
        }
        "askBack" => {
            let done: undo::Done = of(a, 0)?;
            json!([undo::ask_back(&done), undo::stays(&done.deeds)])
        }
        "heard" => {
            let t = text()?;
            json!([heard::wakes(&t), heard::drop_name(&t), heard::intent(&t), heard::is_phantom(&t)])
        }
        "aloud" => {
            let t = text()?;
            json!([aloud::is_english(&t), aloud::spoken(&t), aloud::parts(&aloud::spoken(&t))])
        }
        "mergeSettings" => tried(Prefs::read(json!({})).and_then(|p| p.with(&a[0]))),
        "instructions" => give(talk::instructions(&text()?)),
        "tell" => give(talk::tell(of::<Vec<story::Turn>>(a, 0)?.iter(), of(a, 1)?, &of::<Vec<String>>(a, 2)?)),
        "announcedBy" => give(talk::announced(&text()?)),
        "readClaude" => {
            let r = talk::read(&text()?);
            json!([r.text, moves(&r.calls), r.next, r.done])
        }
        "moves" => {
            let mut m = talk::Moves::default();
            give(of::<Vec<String>>(a, 0)?.iter().map(|s| moves(&m.hear(s))).collect::<Vec<_>>())
        }
        "describe" => {
            let (front, elements, hidden): (Option<ui::Window>, ui::Elements, Vec<String>) = (of(a, 0)?, of(a, 1)?, of(a, 2)?);
            let sight = view::Sight { view: ui::Rect { width: of(a, 3)?, ..Default::default() }, image: view::FRAME, front, elements, hidden, ..Default::default() };
            give(named::describe(&sight, &of::<String>(a, 4)?, of(a, 5)?))
        }
        "called" => {
            let all: ui::Elements = of(a, 0)?;
            json!([named::called(&all, &of::<String>(a, 1)?).iter().map(|e| &e.0).collect::<Vec<_>>(), named::names_of(&all)])
        }
        "sameName" => give(named::same_name(&text()?, &of::<String>(a, 1)?)),
        "readModels" => give(models::read(&a[0])),
        "included" => json!([models::included(&text()?, &of::<String>(a, 1)?), models::family(&text()?)]),
        "viewOf" => {
            let v = view::view_of(of(a, 0)?, of(a, 1)?, view::FRAME);
            json!([v, view::is_coarse(v, view::FRAME)])
        }
        "cover" => give(view::cover(of(a, 0)?)),
        "isHiddenApp" => give(view::is_hidden(&of(a, 0)?, &of::<Vec<String>>(a, 1)?)),
        "atRest" => {
            let n = of::<Vec<i64>>(a, 0)?;
            give(view::at_rest(view::Settling { since: n[0], quiet: n[1], most: n[2], big: of(a, 1)?, ..Default::default() }, n[3], n[4], (n[5], n[6])))
        }
        _ => return Err(format!("there is no {f}")),
    })
}

/// Whole numbers and others are the same to whoever reads them, and so is the kind of space in "5:00 PM".
fn plain(v: Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64()),
        Value::String(s) => s.replace(['\u{202f}', '\u{a0}'], " ").into(),
        Value::Array(a) => a.into_iter().map(plain).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, plain(v))).collect(),
        v => v,
    }
}

#[test]
fn everything_known_is_still_right() {
    // The times in it are those of Greenwich.
    if super::clock::read(0).hour != 0 {
        return;
    }
    let mut wrong = Vec::new();
    for line in include_str!("../../tests/rules.txt").lines() {
        let q: Value = serde_json::from_str(line).unwrap();
        let is = answer(q[0].as_str().unwrap(), q[1].as_array().unwrap()).unwrap_or_else(|e| json!({"wrong": e}));
        if plain(is.clone()) != plain(q[2].clone()) {
            wrong.push(format!("{} {}\n  was {}\n  is  {is}", q[0], q[1], q[2]));
        }
    }
    assert!(wrong.is_empty(), "{} are wrong\n{}", wrong.len(), wrong[..wrong.len().min(8)].join("\n"));
}
