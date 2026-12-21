# -*- coding: utf-8 -*-
"""CLI 全功能矩阵测试（不进入 cargo，只黑盒跑 release CLI）。"""
import json
import shutil
import subprocess
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")

ROOT = Path(__file__).resolve().parents[2]
CLI = ROOT / "dist" / "enginepk.exe"
WORK = ROOT / ".tools" / "clitest"
if WORK.exists():
    shutil.rmtree(WORK, ignore_errors=True)
WORK.mkdir(parents=True)

PASS = 0
FAIL = 0
FAILED = []


def check(name, cond, detail=""):
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  PASS  {name}")
    else:
        FAIL += 1
        FAILED.append(name)
        print(f"  FAIL  {name}  {detail}")


def run(args, cwd=None, timeout=120, stdin=None):
    p = subprocess.run(
        [str(CLI)] + args,
        cwd=str(cwd or WORK),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
        input=stdin,
    )
    return p


def mock_engine(eid, name, script, delay=1, extra=None):
    args = ["mock-uci", "--style", "first", "--script", script, "--delay-ms", str(delay)]
    if extra:
        args += extra
    return {
        "id": eid,
        "name": name,
        "path": str(CLI),
        "args": args,
        "threads": 1,
        "hash_mb": 16,
    }


SHUFFLE_FEN = "3a1k3/9/9/p8/9/9/P8/9/9/3AK4 w - - 0 1"
CHECK_FEN = "4k4/R8/9/9/9/9/9/9/9/5K3 w - - 0 1"
MATE_FEN = "4k4/1N1R1R3/9/9/9/9/4P4/9/9/4K4 w - - 0 1"


def base_config(engines, selected, game_extra):
    game = {
        "total_games": 2,
        "swap_colors_each_game": True,
        "rule": "chinese",
        "game_time_sec": 30,
        "increment_sec": 0,
        "move_time_sec": 0,
        "ponder": False,
        "startup_timeout_sec": 10,
        "max_plies": 100,
        "record_formats": ["pgn", "txt", "json"],
        "record_draws": True,
        "record_dirs": {
            "red_win": "records/red_win",
            "black_win": "records/black_win",
            "draw": "records/draw",
        },
        "initial_fen": SHUFFLE_FEN,
    }
    game.update(game_extra)
    return {
        "variant": "xiangqi",
        "engines": engines,
        "selected": selected,
        "game": game,
        "output_dir": "records",
    }


def write_config(name, config):
    path = WORK / name
    path.write_text(json.dumps(config, ensure_ascii=False, indent=2), encoding="utf-8")
    return path


def jsonl_events(p):
    events = []
    for line in p.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            events.append(json.loads(line))
        except Exception:
            print("   non-json line:", line[:120])
    return events


def of_type(events, kind):
    return [e for e in events if e.get("type") == kind]


def dir_files(d):
    out = []
    if Path(d).exists():
        for f in Path(d).rglob("*"):
            if f.is_file():
                out.append(f)
    return sorted(out)


def shuffle_engines(delay=1, tag=""):
    return [
        mock_engine("red"+tag, "红士"+tag, "d0e1,e1d0,d0e1,e1d0", delay),
        mock_engine("black"+tag, "黑士"+tag, "d9e8,e8d9,d9e8,e8d9", delay),
    ]


print("== 1. version / help ==")
p = run(["--version"])
print("   ", p.stdout.strip())
check("--version exits 0 & has version", p.returncode == 0 and "enginepk " in p.stdout, p.stderr)
p = run(["--help"])
for word in ["run", "probe", "engines", "validate", "init", "mock-uci"]:
    check(f"--help lists {word}", word in p.stdout)
p = run(["run", "--help"])
for word in ["--events", "--games", "--rule", "--engines", "--fen", "--record-dir", "--record-formats", "--no-draw-records", "--flat-records", "--resume", "--ponder"]:
    check(f"run --help lists {word}", word in p.stdout)

print("== 2. init / engines / validate ==")
blank = WORK / "blank.json"
p = run(["init", "--output", str(blank), "--force"])
check("init blank ok", p.returncode == 0 and blank.is_file() and "已生成空白配置" in p.stdout, p.stdout + p.stderr)
cfg = json.loads(blank.read_text(encoding="utf-8"))
check("blank config: engines empty & defaults", cfg["engines"] == [] and cfg["game"]["record_formats"] == ["pgn", "txt", "json"] and cfg["ui"]["language"] == "zh-CN")
p = run(["--config", str(blank), "engines"])
check("engines on blank config", p.returncode == 0 and "已选" not in p.stdout, p.stdout + p.stderr)
p = run(["init", "--output", str(blank)])
check("init refuses overwrite without --force", p.returncode != 0 and "已存在" in (p.stdout + p.stderr))
listed = WORK / "listed.json"
p = run(["init", "--output", str(listed), "--force", "--engine", str(CLI), "--engine", str(CLI)])
check("init --engine registers two selected", p.returncode == 0 and "已登记 2 个引擎" in p.stdout, p.stdout + p.stderr)
lc = json.loads(listed.read_text(encoding="utf-8"))
check("init --engine config selected count 2", len(lc["engines"]) == 2 and len(lc["selected"]) == 2 and lc["engines"][0]["id"] != lc["engines"][1]["id"])
p = run(["--config", str(listed), "engines"])
check("engines lists [已选]", p.returncode == 0 and p.stdout.count("[已选]") == 2, p.stdout)
p = run(["--config", str(listed), "validate"])
check("validate on generated config ok", p.returncode == 0 and "配置有效" in p.stdout and "第   1 盘" in p.stdout, p.stdout + p.stderr)

print("== 3. probe ==")
p = run(["probe", "--path", str(CLI), "--arg", "mock-uci", "--json"])
try:
    info = json.loads(p.stdout)
except Exception as e:
    info = {}
    print("   probe parse error", e, p.stdout[:200], p.stderr[:200])
check("probe --json ok", p.returncode == 0 and info.get("name") == "EnginePKMock 0.1", str(info)[:200])
names = [o["name"] for o in info.get("options", [])]
check("probe options include Threads/Hash/Style/Seed/Label/Reset Counter", all(n in names for n in ["Threads", "Hash", "Style", "Seed", "Label", "Reset Counter"]), str(names))
p = run(["probe", "--path", str(CLI), "--arg", "mock-uci"])
check("probe human output", p.returncode == 0 and "UCI 选项（7 个）" in p.stdout and "EnginePKMock 0.1" in p.stdout, p.stdout[:300])
p = run(["probe", "--path", str(WORK / "no-such-engine.exe")])
check("probe missing exe fails", p.returncode != 0, p.stdout + p.stderr)

print("== 4. engines / validate with mock engines ==")
engines = shuffle_engines()
cfg_path = write_config("matrix.json", base_config(engines, ["red", "black"], {}))
p = run(["--config", str(cfg_path), "engines"])
check("engines shows names & options", p.returncode == 0 and "[已选] 红士" in p.stdout and "自带选项=0" in p.stdout and "存在: true" in p.stdout, p.stdout + p.stderr)
p = run(["--config", str(cfg_path), "validate"])
print(p.stdout)
check("validate prints schedule (2 games, swap colors)", p.returncode == 0 and "红士（红） vs 黑士（黑）" in p.stdout and "黑士（红） vs 红士（黑）" in p.stdout, p.stdout + p.stderr)
bad = base_config(engines, ["red"], {})
bad["game"]["total_games"] = 1
badp = write_config("bad.json", bad)
p = run(["--config", str(badp), "validate"])
check("validate rejects <2 selected", p.returncode != 0 and "至少勾选两个引擎" in (p.stdout + p.stderr), p.stdout + p.stderr)
p = run(["--config", str(WORK / "missing.json"), "engines"])
check("missing config gives clear error", p.returncode != 0 and "找不到配置文件" in (p.stdout + p.stderr), p.stdout + p.stderr)

print("== 5. run human (1 game) ==")
d = WORK / "human"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 1, "record_dirs": {"red_win": str(d / "rw"), "black_win": str(d / "bw"), "draw": str(d / "dr")}})
cp = write_config("human.json", cfg)
p = run(["--config", str(cp), "run", "--events", "human", "--games", "1"])
out = p.stdout
check("human run exit 0", p.returncode == 0, p.stderr[-500:])
check("human run shows match header", "EnginePK" in out and "中国象棋引擎对战" in out and "总盘数 1" in out)
check("human run shows moves & result", "炮" in out or "车" in out or "兵" in out or "士" in out or "仕" in out or "相" in out or "马" in out, out[:500])
check("human run shows record saved paths", "棋谱已保存" in out and "和棋" in out, out[-600:])
check("human run writes 3 draw files", len(dir_files(d / "dr")) == 3, str(dir_files(d / "dr")))

print("== 6. run jsonl (2 games) ==")
d = WORK / "jsonl"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 2, "record_dirs": {"red_win": str(d / "rw"), "black_win": str(d / "bw"), "draw": str(d / "dr")}})
cp = write_config("jsonl.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl"])
ev = jsonl_events(p)
check("jsonl run exit 0", p.returncode == 0, p.stderr[-500:])
check("jsonl has stable event sequence", len(of_type(ev, "match_start")) == 1 and len(of_type(ev, "game_start")) == 2 and len(of_type(ev, "game_end")) == 2 and len(of_type(ev, "progress")) == 2 and len(of_type(ev, "match_end")) == 1, str({k: len(of_type(ev, k)) for k in set(e.get("type") for e in ev)}))
ms = of_type(ev, "match_start")[0]
check("match_start fields", ms["variant"] == "xiangqi" and ms["total_games"] == 2 and len(ms["schedule"]) == 2 and len(ms["engines"]) == 2 and ms["time_control"]["game_time_ms"] == 30000, str(ms)[:300])
gs = of_type(ev, "game_start")
check("game_start swaps colors on game 2", gs[0]["red"]["id"] == "red" and gs[1]["red"]["id"] == "black")
check("game_start initial_fen preserved", gs[0]["initial_fen"] == SHUFFLE_FEN)
mp = of_type(ev, "move_played")
sum_plies = sum(e["plies"] for e in of_type(ev, "game_end"))
check("move_played events with notation/uci/fen", len(mp) == sum_plies and len(mp) >= 16 and all(e.get("uci") and e.get("notation") and e.get("fen") for e in mp), f"{len(mp)} vs {sum_plies}")
check("thinking events contain summary & pv_notation", len(of_type(ev, "thinking")) > 0 and all("summary" in e and "pv_notation" in e and "raw" in e for e in of_type(ev, "thinking")[:5]))
ge = of_type(ev, "game_end")
check("game_end: draw + reason threefold_repetition + 3 records", all(e["result"] == "draw" and e["reason"] == "threefold_repetition" and len(e["record_paths"]) == 3 for e in ge), str(ge[0])[:400])
me = of_type(ev, "match_end")[0]
check("match_end summary", me["finished_games"] == 2 and me["draws"] == 2 and me["decided"] == 0 and me["aborted"] is False and len(me["records"]) == 6 and len(me["scoreboard"]) == 2)
check("scoreboard points 1.0 each", all(abs(r["points"] - 1.0) < 1e-9 and r["games"] == 2 and r["draws"] == 2 for r in me["scoreboard"]), str(me["scoreboard"]))
files = dir_files(d / "dr")
check("2 games x 3 formats = 6 files in draw folder", len(files) == 6 and {f.suffix for f in files} == {".pgn", ".txt", ".json"}, str([f.name for f in files]))
# PGN/TXT/JSON contents
pgn = [f for f in files if f.suffix == ".pgn"][0].read_text(encoding="utf-8")
check("PGN has tags & ICCS+Chinese annotations", "[Event " in pgn and "[Result \"1/2-1/2\"]" in pgn and "{" in pgn and "士" in pgn or "仕" in pgn, pgn[:200])
txt = [f for f in files if f.suffix == ".txt"][0].read_text(encoding="utf-8")
check("TXT has Chinese header & moves & FEN", "着法（中文纵线记谱）" in txt and "起始局面（FEN）" in txt and "最终局面（FEN）" in txt)
js = json.loads([f for f in files if f.suffix == ".json"][0].read_text(encoding="utf-8"))
check("JSON schema & moves", js.get("schema") == "enginepk.xiangqi.record/v1" and js.get("move_count") == 8 and len(js.get("moves", [])) == 8 and js["moves"][0].get("iccs") and js["moves"][0].get("chinese") and js["moves"][0].get("fen_after"))

print("== 7. run overrides ==")
d = WORK / "overrides"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 5})
cp = write_config("overrides.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl", "--games", "3", "--record-dir", str(d / "rec"), "--record-formats", "pgn,json", "--rule", "tian-tian", "--game-time", "20", "--increment", "1", "--move-time", "5", "--ponder", "--max-plies", "40", "--engines", "black,red"])
ev = jsonl_events(p)
check("override run exit 0", p.returncode == 0, p.stderr[-500:])
ms = of_type(ev, "match_start")[0]
check("--games 3 / --rule tian-tian", ms["total_games"] == 3 and ms["rule"] == "tian_tian", str(ms)[:200])
tc = ms["time_control"]
check("--game-time/--increment/--move-time/--ponder", tc["game_time_ms"] == 20000 and tc["increment_ms"] == 1000 and tc["move_time_ms"] == 5000 and tc["ponder"] is True, str(tc))
gs = of_type(ev, "game_start")
check("--engines black,red sets game-1 red to black (then swaps)", gs[0]["red"]["id"] == "black" and gs[0]["black"]["id"] == "red" and gs[1]["red"]["id"] == "red", str([(e["red"]["id"], e["black"]["id"]) for e in gs]))
check("--record-formats pgn,json only", {f.suffix for f in dir_files(d / "rec")} == {".pgn", ".json"}, str({f.suffix for f in dir_files(d / "rec")}))
check("--record-dir used", len(dir_files(d / "rec" / "draw")) == 6, str(len(dir_files(d / "rec" / "draw"))))

d = WORK / "flat"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 1})
cp = write_config("flat.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl", "--record-dir", str(d), "--flat-records", "--record-formats", "txt"])
ev = jsonl_events(p)
ge = of_type(ev, "game_end")[0]
check("--flat-records: file directly in output dir", p.returncode == 0 and len(ge["record_paths"]) == 1 and Path(ge["record_paths"][0]).parent == d, str(ge["record_paths"]))

d = WORK / "nodraw"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 1})
cp = write_config("nodraw.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl", "--record-dir", str(d), "--no-draw-records"])
ev = jsonl_events(p)
ge = of_type(ev, "game_end")[0]
check("--no-draw-records writes no record for draw but counts stats", p.returncode == 0 and ge["record_paths"] == [] and of_type(ev, "match_end")[0]["draws"] == 1, str(ge["record_paths"]))

d = WORK / "fen"
d.mkdir()
engines = [mock_engine("r", "红方", "d8e8", 1), mock_engine("b", "黑方", "a0a1", 1)]
cfg = base_config(engines, ["r", "b"], {"total_games": 1, "record_dirs": {"red_win": str(d / "rw"), "black_win": str(d / "bw"), "draw": str(d / "dr")}})
cp = write_config("mate.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl", "--fen", MATE_FEN])
ev = jsonl_events(p)
ge = of_type(ev, "game_end")[0] if of_type(ev, "game_end") else {}
check("--fen mate-in-one: red wins in 1 ply, checkmate", p.returncode == 0 and ge.get("result") == "red_win" and ge.get("reason") == "checkmate" and ge.get("plies") == 1, str(ge)[:300])
check("red_win folder gets pgn/txt/json", len(dir_files(d / "rw")) == 3, str(dir_files(d / "rw")))

print("== 8. pause / resume / stop via stdin ==")
import threading, time
d = WORK / "control"
d.mkdir()
engines = shuffle_engines(delay=40)
cfg = base_config(engines, ["red", "black"], {"total_games": 4, "game_time_sec": 60, "record_dirs": {"red_win": str(d / "rw"), "black_win": str(d / "bw"), "draw": str(d / "dr")}})
cp = write_config("control.json", cfg)
proc = subprocess.Popen([str(CLI), "--config", str(cp), "run", "--events", "jsonl"], cwd=str(WORK), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
lines = []
def reader():
    for line in proc.stdout:
        lines.append(line)
th = threading.Thread(target=reader, daemon=True); th.start()
time.sleep(0.8)
proc.stdin.write("pause\n"); proc.stdin.flush()
time.sleep(0.8)
n1 = len(lines)
time.sleep(0.6)
n2 = len(lines)
saw_paused = any('"state":"paused"' in l or '"state": "paused"' in l for l in lines)
proc.stdin.write("resume\n"); proc.stdin.flush()
time.sleep(0.8)
saw_running_again = sum(1 for l in lines if '"state": "running"' in l or '"state":"running"' in l) >= 2
# 等第一盘完成（最多 20 秒）
deadline = time.time() + 30
def parsed_lines():
    out = []
    for l in list(lines):
        try: out.append(json.loads(l))
        except Exception: pass
    return out
while time.time() < deadline and len([e for e in parsed_lines() if e.get("type") == "game_end"]) < 1:
    time.sleep(0.1)
saw_game_end = len([e for e in parsed_lines() if e.get("type") == "game_end"]) >= 1
try:
    proc.stdin.write("stop\n"); proc.stdin.flush()
except OSError:
    pass
try:
    rc = proc.wait(timeout=15)
except subprocess.TimeoutExpired:
    proc.kill(); rc = -1
th.join(timeout=3)
ev = []
for l in lines:
    try: ev.append(json.loads(l))
    except Exception: pass
me = of_type(ev, "match_end")
check("pause emitted Paused state", saw_paused, str([e.get("state") for e in ev if e.get("type") == "status"][:10]))
check("pause stops event flow", n2 == n1, f"{n1}->{n2}")
check("resume returns to Running", saw_running_again)
check("first game completed before stop", len(of_type(ev, "game_end")) >= 1)
check("stop -> aborted MatchEnd & exit 0", rc == 0 and me and me[0]["aborted"] is True and 1 <= me[0]["finished_games"] < 4, f"rc={rc} me={me[:1]}")

print("== 9. --resume smoke ==")
d = WORK / "resume"
d.mkdir()
cfg = base_config(shuffle_engines(), ["red", "black"], {"total_games": 4, "record_dirs": {"red_win": str(d / "rw"), "black_win": str(d / "bw"), "draw": str(d / "dr")}})
cp = write_config("resume.json", cfg)
p = run(["--config", str(cp), "run", "--events", "jsonl"])
ev = jsonl_events(p)
check("baseline 4 games ok", p.returncode == 0 and len(of_type(ev, "game_end")) == 4)
st = {
    "finished_games": 1, "decided": 0, "draws": 1, "red_wins": 0, "black_wins": 0,
    "records": of_type(ev, "game_end")[0]["record_paths"],
    "scoreboard": of_type(ev, "progress")[0]["scoreboard"],
    "elapsed_ms": 1000,
}
sp = WORK / "resume_state.json"
sp.write_text(json.dumps(st), encoding="utf-8")
p = run(["--config", str(cp), "run", "--events", "jsonl", "--resume", str(sp)])
ev2 = jsonl_events(p)
check("resume only plays games 2..4", p.returncode == 0 and [e["game"] for e in of_type(ev2, "game_start")] == [2, 3, 4] and len(of_type(ev2, "game_end")) == 3)
check("resume cumulative progress/final", [e["finished_games"] for e in of_type(ev2, "progress")] == [2, 3, 4] and of_type(ev2, "match_end")[0]["finished_games"] == 4 and len(of_type(ev2, "match_end")[0]["records"]) == 12, str(of_type(ev2, "match_end")[0])[:300])

print("== 10. mock-uci raw protocol handshake ==")
p = subprocess.run([str(CLI), "mock-uci"], input="uci\nisready\nposition startpos\ngo movetime 50\nquit\n", capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=20)
check("mock-uci speaks UCI (name/uciok/readyok/bestmove)", "id name EnginePKMock" in p.stdout and "uciok" in p.stdout and "readyok" in p.stdout and "bestmove " in p.stdout, p.stdout[:400])

print()
print(f"RESULT: {PASS} passed, {FAIL} failed")
if FAILED:
    print("FAILED:", FAILED)
sys.exit(1 if FAIL else 0)


