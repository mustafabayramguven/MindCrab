#!/usr/bin/env python3
"""Writes a small vault for the emulator check: six done days before today (with
today's done task the chain is 7 and the milestone shows), today's tasks with a big task and subtasks, a timed
block, a repeating task and three habits."""
import datetime as dt
import pathlib
import sys

vault = pathlib.Path(sys.argv[1])
today = dt.date.today()
day = lambda n: (today + dt.timedelta(days=n)).isoformat()

(vault / "Journal").mkdir(parents=True, exist_ok=True)
for n in range(-7, 0):
    done = f"- [x] Kitap oku ✅ {day(n)}\n" if n >= -6 else ""
    (vault / "Journal" / f"{day(n)}.md").write_text(f"# {day(n)}\n\n{done}- [ ] Eski iş 📅 {day(n)}\n")
(vault / "Journal" / f"{day(0)}.md").write_text(f"""# {day(0)}

- [ ] Sunum hazırla #okul ⏫ 📅 {day(0)}
    - [x] Kaynakları topla
    - [ ] Slaytları yaz
    - [ ] Prova yap
- [ ] 18:00 - 19:30 Spor salonu #spor 📅 {day(0)}
- [ ] Su faturası 🔼 📅 {day(0)}
- [ ] Haftalık plan 🔁 every monday 📅 {day(0)}
- [x] Kahvaltı ✅ {day(0)}
""")
(vault / "Journal" / f"{day(1)}.md").write_text(
    f"# {day(1)}\n\n- [ ] Market alışverişi #ev 📅 {day(1)}\n- [ ] 10:00 - 11:00 Ders #okul 📅 {day(1)}\n"
)
(vault / "Projects").mkdir(exist_ok=True)
(vault / "Projects" / "Tez.md").write_text("""# Tez

- [ ] Tez taslağını bitir #okul
    - [x] Literatür taraması
    - [x] Yöntem bölümü
    - [ ] Bulgular
    - [ ] Tartışma
    - [ ] Özet
""")

(vault / "Spor").mkdir(exist_ok=True)
# Moves written as plain bullets, not checkboxes: they still count as subtasks.
(vault / "Spor" / "Antrenman takvimi.md").write_text("""# Antrenman takvimi

- [ ] Antrenman
    - Squat 4×5
    - Bench press 4×6
    - Barbell row 3×8
""")

log = []
# Habits kept until 12 days ago, then a gap, so the chain today is exactly 7
# (6 done days + today) and the 7-day celebration shows.
for n in range(-30, -11):
    if n % 3 != 0:
        log.append(f"- log {day(n)} su =8")
    log.append(f"- log {day(n)} kitap done")
    if n % 9 == 0:
        log.append(f"- log {day(n)} seker slip")
log.append(f"- log {day(0)} su =3")
log.append(f"- log {day(0)} kitap done")
(vault / "DayCrab").mkdir(exist_ok=True)
(vault / "DayCrab" / "Habits.md").write_text(
    "# Alışkanlıklar\n\n"
    f"- habit su | Su iç | count 8 | daily | since {day(-30)}\n"
    f"- habit kitap | Kitap oku | check | weekly 5 | since {day(-30)}\n"
    f"- habit seker | Şeker yok | bad | daily | since {day(-30)}\n\n"
    "## Kayıt\n\n" + "\n".join(log) + "\n"
)
print("seeded", vault)
