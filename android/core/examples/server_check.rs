//! Drives the core like DayCrab does, against a real MindCrab server seeded by
//! `android/daycrab/e2e/seed.py`, then checks the vault files on the server changed.
//! `cargo run --example server_check -- http://127.0.0.1:3436 <token> <vault dir>`
use mindcrab_core::*;
use std::path::PathBuf;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (url, token, vault) = (a[1].clone(), a[2].clone(), PathBuf::from(&a[3]));
    let dir = tempfile::tempdir().unwrap();
    let mc = MindCrab::new(dir.path().to_string_lossy().into()).unwrap();
    let date_of = |off: &str| {
        String::from_utf8(
            std::process::Command::new("date")
                .args(["-d", off, "+%F"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_string()
    };
    let today = date_of("today");
    let mut fails = 0;
    let mut check = |name: &str, ok: bool| {
        println!("{} {name}", if ok { "OK  " } else { "FAIL" });
        if !ok {
            fails += 1;
        }
    };

    mc.configure(url, token).expect("configure");
    let r = mc.sync().expect("sync");
    check("first sync downloads the vault", r.downloaded >= 10);

    let chain = mc.chain(today.clone()).unwrap();
    println!(
        "     chain {} best {} freezes {}/{} milestone {:?} mood {:?}",
        chain.streak,
        chain.best,
        chain.freezes_used,
        chain.freezes_left + chain.freezes_used,
        chain.milestone,
        chain.mood
    );
    check(
        "chain is 7 today and the milestone shows",
        chain.streak == 7 && chain.milestone == Some(7) && chain.today_active,
    );

    let list = mc.smart_list(SmartList::Today, today.clone(), None);
    let names: Vec<_> = list.iter().map(|t| t.title.clone()).collect();
    println!("     today: {names:?}");
    check(
        "today list has the big task with 1/3 subtasks",
        list.iter()
            .any(|t| t.title.contains("Sunum") && t.subtasks_total == 3 && t.subtasks_done == 1),
    );
    let overdue = mc.smart_list(SmartList::Overdue, today.clone(), None);
    check("old open tasks show as overdue", overdue.len() == 7);
    check(
        "tag filter works",
        mc.smart_list(SmartList::Week, today.clone(), Some("okul".into()))
            .iter()
            .all(|t| t.tags.contains(&"okul".to_string())),
    );

    // Someone adds a line on the server (another device), so the phone's line numbers
    // are off by one there: the queued tick has to find its line again.
    let daypath = vault.join(format!("Journal/{today}.md"));
    let c = std::fs::read_to_string(&daypath).unwrap();
    std::fs::write(
        &daypath,
        c.replacen("\n\n", "\n\n- [ ] Başka cihazdan eklendi\n", 1),
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));

    // Widget tick on a plain task.
    let bill = list
        .iter()
        .find(|t| t.title.contains("Su faturası"))
        .unwrap()
        .clone();
    mc.set_done(
        TaskRef {
            path: bill.path.clone(),
            line: bill.line,
            raw: bill.raw.clone(),
        },
        bill.text.clone(),
        true,
        today.clone(),
    )
    .unwrap();
    // Same tap again (double tap from a stale widget) must not untick it.
    let again = mc.set_done(
        TaskRef {
            path: bill.path.clone(),
            line: bill.line,
            raw: bill.raw.clone(),
        },
        bill.text.clone(),
        true,
        today.clone(),
    );
    check(
        "a second tap from a stale widget keeps it done",
        again.map(|d| d.done).unwrap_or(false),
    );

    // Big task widget: tick one subtask of the project.
    let proj = mc
        .projects(false)
        .into_iter()
        .find(|t| t.title.contains("Tez"))
        .unwrap();
    let subs = mc.subtasks(proj.path.clone(), proj.line);
    let s = subs.iter().find(|t| t.title == "Bulgular").unwrap().clone();
    mc.set_done(
        TaskRef {
            path: s.path.clone(),
            line: s.line,
            raw: s.raw.clone(),
        },
        s.text.clone(),
        true,
        today.clone(),
    )
    .unwrap();
    let proj = mc
        .find_task(proj.path.clone(), proj.text.clone(), proj.line)
        .unwrap();
    check(
        "big task counts 3/5 after the tick",
        proj.subtasks_done == 3 && proj.subtasks_total == 5,
    );

    // Shift the project note on the server too, so the new subtask's parent moved there.
    let tez = vault.join("Projects/Tez.md");
    let c = std::fs::read_to_string(&tez).unwrap();
    std::fs::write(
        &tez,
        c.replacen("\n\n", "\n\nNotlar: danışmanla perşembe.\n\n", 1),
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));

    // Add a subtask from the big task widget's "+".
    mc.add_subtask(
        TaskRef {
            path: proj.path.clone(),
            line: proj.line,
            raw: proj.raw.clone(),
        },
        TaskDraft {
            text: "Kaynakça".into(),
            date: None,
            start: None,
            end: None,
            priority: 0,
            recur: None,
        },
    )
    .unwrap();
    let proj = mc
        .find_task(proj.path.clone(), proj.text.clone(), proj.line)
        .unwrap();
    check("subtask added from the widget", proj.subtasks_total == 6);

    // Repeating task: ticking it makes the next one.
    let rep = list
        .iter()
        .find(|t| t.title.contains("Haftalık plan"))
        .unwrap()
        .clone();
    let d = mc
        .set_done(
            TaskRef {
                path: rep.path.clone(),
                line: rep.line,
                raw: rep.raw.clone(),
            },
            rep.text.clone(),
            true,
            today.clone(),
        )
        .unwrap();
    println!("     repeat next: {:?}", d.next_date);
    check("repeating task gets a next date", d.next_date.is_some());

    // Quick add in Turkish.
    let p = mc.parse_quick(
        "yarın saat 10 ders çalış #okul !!".into(),
        today.clone(),
        vec![],
    );
    println!(
        "     parsed: text={:?} date={:?} start={:?} prio={} tags={:?}",
        p.text, p.date, p.start, p.priority, p.tags
    );
    check(
        "quick add understands yarın, saat 10, #okul",
        p.date.is_some()
            && p.start.as_deref() == Some("10:00")
            && p.tags == vec!["okul".to_string()],
    );
    mc.add_task_tree(
        TaskDraft {
            text: p.text.clone(),
            date: p.date.clone(),
            start: p.start.clone(),
            end: p.end.clone(),
            priority: p.priority,
            recur: p.recur.clone(),
        },
        vec!["Kitap".into(), "Defter".into()],
        today.clone(),
    )
    .unwrap();

    // Calendar drag: move the gym block to tomorrow 19:00-20:30.
    let gym = list
        .iter()
        .find(|t| t.title.contains("Spor"))
        .unwrap()
        .clone();
    let tomorrow = date_of("tomorrow");
    mc.update_task(
        TaskRef {
            path: gym.path.clone(),
            line: gym.line,
            raw: gym.raw.clone(),
        },
        TaskChange {
            text: None,
            date: Some(tomorrow.clone()),
            start: Some("19:00".into()),
            end: Some("20:30".into()),
            priority: None,
            done: None,
        },
        today.clone(),
    )
    .unwrap();
    let moved = mc.agenda(tomorrow.clone(), tomorrow.clone(), false);
    check(
        "calendar move lands on tomorrow 19:00",
        moved.iter().any(|t| {
            t.title.contains("Spor")
                && t.time.as_deref() == Some("19:00")
                && t.end.as_deref() == Some("20:30")
        }),
    );

    // Night tap: the phone is already past midnight (its day is tomorrow) while the
    // server's clock still says today. The ✅ must carry the phone's day.
    let market = mc
        .agenda(tomorrow.clone(), tomorrow.clone(), false)
        .into_iter()
        .find(|t| t.title.contains("Market"))
        .unwrap();
    mc.set_done(
        TaskRef {
            path: market.path.clone(),
            line: market.line,
            raw: market.raw.clone(),
        },
        market.text.clone(),
        true,
        tomorrow.clone(),
    )
    .unwrap();

    // Plain bullets under a task are its subtasks; ticking one gives it a checkbox.
    let gym = mc.find_task("Spor/Antrenman takvimi.md".into(), "Antrenman".into(), 3);
    check(
        "plain bullets under a task count as 0/3 subtasks",
        gym.as_ref()
            .is_some_and(|t| t.subtasks_total == 3 && t.subtasks_done == 0),
    );
    if let Some(gym) = gym {
        let squat = mc.subtasks(gym.path.clone(), gym.line).remove(0);
        mc.set_done(
            TaskRef {
                path: squat.path.clone(),
                line: squat.line,
                raw: squat.raw.clone(),
            },
            squat.text.clone(),
            true,
            today.clone(),
        )
        .unwrap();
    }

    // Habits: +1 water from the widget, slip on sugar.
    mc.log_habit("su".into(), today.clone(), HabitOp::Plus, today.clone())
        .unwrap();
    let hs = mc.habits(today.clone());
    for h in &hs {
        println!(
            "     habit {} {:?} today {} streak {} best {} score {} week {}",
            h.id, h.kind, h.today_value, h.streak, h.best_streak, h.score, h.week_done
        );
    }
    check(
        "water is 4/8 after +1",
        hs.iter().any(|h| h.id == "su" && h.today_value == 4),
    );
    check(
        "weekly book habit counts the week",
        hs.iter().any(|h| h.id == "kitap" && h.week_done >= 1),
    );
    check(
        "sugar habit has a score between 0 and 100",
        hs.iter()
            .any(|h| h.id == "seker" && h.score > 0 && h.score <= 100),
    );

    let n = mc.carry_over(today.clone()).unwrap();
    check("carry over moves the 7 old tasks to today", n == 7);

    let ws = mc.week_stats(today.clone()).unwrap();
    println!(
        "     week done {} prev {} rate {:.2} weeks {:?}",
        ws.done_week, ws.done_prev_week, ws.rate, ws.weeks
    );
    check("week stats count done tasks", ws.done_week >= 3);

    let sent = mc.flush_pending().unwrap();
    println!("     flushed {sent}, pending {}", mc.status().pending);
    check("nothing left to send", mc.status().pending == 0);

    let read = |p: &str| std::fs::read_to_string(vault.join(p)).unwrap_or_default();
    let day = read(&format!("Journal/{today}.md"));
    check(
        "server: bill ticked though its line moved there",
        day.contains("- [x] Su faturası") && day.contains("Başka cihazdan eklendi"),
    );
    check(
        "server: repeat made the next one",
        day.matches("Haftalık plan").count() >= 1,
    );
    check(
        "server: subtask ticked and added",
        read("Projects/Tez.md").contains("- [x] Bulgular")
            && read("Projects/Tez.md").contains("Kaynakça"),
    );
    check(
        "server: habit +1 logged",
        read("DayCrab/Habits.md").contains(&format!("- log {today} su +1")),
    );
    let tom = read(&format!("Journal/{tomorrow}.md"));
    println!(
        "---- server Journal/{today}.md\n{day}---- Journal/{tomorrow}.md\n{tom}---- Projects/Tez.md\n{}",
        read("Projects/Tez.md")
    );
    check(
        "server: quick add with subtasks",
        tom.contains("ders çalış") && tom.contains("Defter"),
    );
    check(
        "server: a tap after midnight is stamped with the phone's day",
        tom.lines()
            .any(|l| l.contains("[x] Market") && l.contains(&format!("✅ {tomorrow}"))),
    );
    check(
        "server: gym moved to tomorrow 19:00-20:30",
        day.contains(&format!("19:00 - 20:30 Spor salonu #spor 📅 {tomorrow}"))
            || tom.contains("19:00 - 20:30 Spor salonu"),
    );

    let gym = read("Spor/Antrenman takvimi.md");
    println!("---- Spor/Antrenman takvimi.md\n{gym}");
    check(
        "server: ticked plain move got a checkbox and ✅, others got none",
        gym.contains(&format!("    - [x] Squat 4×5 ✅ {today}\n"))
            && gym.contains("    - Bench press 4×6\n"),
    );

    println!("{fails} failed");
    std::process::exit(if fails == 0 { 0 } else { 1 });
}
