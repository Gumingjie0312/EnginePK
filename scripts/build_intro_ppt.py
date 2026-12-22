# -*- coding: utf-8 -*-
"""Build the animated EnginePK introduction/usage deck (base layout)."""
import json
import os
from pathlib import Path

from pptx import Presentation
from pptx.util import Inches, Pt
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE
from pptx.enum.text import PP_ALIGN, MSO_ANCHOR
from pptx.oxml.ns import qn
from lxml import etree

ROOT = Path(r"D:\enginepk")
ASSETS = Path(os.environ.get("PPT_ASSETS", Path(os.environ.get("TEMP", ".")) / "enginepk-ppt-assets"))
OUT = ROOT / "EnginePK-介绍与使用.pptx"
PLAN_OUT = ASSETS / "anim_plan.json"

# Palette ---------------------------------------------------------------
BG = RGBColor(6, 21, 18)
PANEL = RGBColor(14, 43, 36)
PANEL2 = RGBColor(18, 54, 45)
PANEL3 = RGBColor(22, 66, 54)
EDGE = RGBColor(38, 86, 73)
JADE = RGBColor(51, 218, 170)
JADE_DIM = RGBColor(16, 76, 62)
IVORY = RGBColor(246, 241, 227)
SOFT = RGBColor(188, 211, 201)
MUTED = RGBColor(120, 153, 141)
FAINT = RGBColor(76, 111, 99)
AMBER = RGBColor(246, 200, 95)
DARK = RGBColor(4, 28, 22)
RED = RGBColor(240, 126, 112)

FONT = "Microsoft YaHei"
FONT_EN = "Segoe UI"
MONO = "Consolas"

prs = Presentation()
prs.slide_width = Inches(13.333)
prs.slide_height = Inches(7.5)
BLANK = prs.slide_layouts[6]
ANIM = {}


def rgb_hex(c):
    return "%02X%02X%02X" % (c[0], c[1], c[2])


def set_east_asian(run, name):
    rPr = run._r.get_or_add_rPr()
    ea = rPr.find(qn("a:ea"))
    if ea is None:
        ea = rPr.makeelement(qn("a:ea"), {})
        rPr.append(ea)
    ea.set("typeface", name)
    cs = rPr.find(qn("a:cs"))
    if cs is None:
        cs = rPr.makeelement(qn("a:cs"), {})
        rPr.append(cs)
    cs.set("typeface", name)


def style_run(run, text, size, color, bold=False, font=FONT, italic=False, spacing=None):
    run.text = text
    run.font.name = font
    run.font.size = Pt(size)
    run.font.bold = bold
    run.font.italic = italic
    run.font.color.rgb = color
    set_east_asian(run, font)
    if spacing is not None:
        rPr = run._r.get_or_add_rPr()
        rPr.set("spc", str(int(spacing * 100)))


def add_text(slide, x, y, w, h, paragraphs, name=None, anchor=MSO_ANCHOR.TOP,
             margins=(0, 0, 0, 0), align=PP_ALIGN.LEFT, wrap=True, line_spacing=None):
    box = slide.shapes.add_textbox(Inches(x), Inches(y), Inches(w), Inches(h))
    if name:
        box.name = name
    tf = box.text_frame
    tf.clear()
    tf.word_wrap = wrap
    tf.margin_left = Inches(margins[0])
    tf.margin_top = Inches(margins[1])
    tf.margin_right = Inches(margins[2])
    tf.margin_bottom = Inches(margins[3])
    tf.vertical_anchor = anchor
    for i, spec in enumerate(paragraphs):
        p = tf.paragraphs[0] if i == 0 else tf.add_paragraph()
        p.alignment = spec.get("align", align)
        if spec.get("space_before") is not None:
            p.space_before = Pt(spec["space_before"])
        if spec.get("space_after") is not None:
            p.space_after = Pt(spec["space_after"])
        ls = spec.get("line_spacing", line_spacing)
        if ls is not None:
            p.line_spacing = ls
        runs = spec.get("runs")
        if runs is None:
            runs = [(spec["text"], spec.get("size", 14), spec.get("bold", False),
                     spec.get("color", IVORY), spec.get("font", FONT), spec.get("spacing"))]
        for item in runs:
            text, size, bold, color, font = item[:5]
            spacing = item[5] if len(item) > 5 else None
            r = p.add_run()
            style_run(r, text, size, color, bold, font, spacing=spacing)
    return box


def add_rect(slide, x, y, w, h, fill, line=None, radius=0.10, name=None,
             shape=MSO_SHAPE.ROUNDED_RECTANGLE, line_width=1.1):
    shp = slide.shapes.add_shape(shape, Inches(x), Inches(y), Inches(w), Inches(h))
    if name:
        shp.name = name
    if shape == MSO_SHAPE.ROUNDED_RECTANGLE:
        try:
            shp.adjustments[0] = radius
        except Exception:
            pass
    if fill is None:
        shp.fill.background()
    else:
        shp.fill.solid()
        shp.fill.fore_color.rgb = fill
    if line is None:
        shp.line.fill.background()
    else:
        shp.line.color.rgb = line
        shp.line.width = Pt(line_width)
    try:
        shp.shadow.inherit = False
    except Exception:
        pass
    tf = shp.text_frame
    tf.clear()
    tf.margin_left = Inches(0.24)
    tf.margin_right = Inches(0.22)
    tf.margin_top = Inches(0.18)
    tf.margin_bottom = Inches(0.14)
    return shp


def add_card(slide, x, y, w, h, paragraphs, name, fill=PANEL, line=EDGE,
             margins=(0.32, 0.28, 0.28, 0.22), anchor=MSO_ANCHOR.TOP, radius=0.085):
    shp = add_rect(slide, x, y, w, h, fill, line, radius, name)
    tf = shp.text_frame
    tf.word_wrap = True
    tf.vertical_anchor = anchor
    tf.margin_left = Inches(margins[0])
    tf.margin_top = Inches(margins[1])
    tf.margin_right = Inches(margins[2])
    tf.margin_bottom = Inches(margins[3])
    for i, spec in enumerate(paragraphs):
        p = tf.paragraphs[0] if i == 0 else tf.add_paragraph()
        p.alignment = spec.get("align", PP_ALIGN.LEFT)
        if spec.get("space_before") is not None:
            p.space_before = Pt(spec["space_before"])
        if spec.get("space_after") is not None:
            p.space_after = Pt(spec["space_after"])
        if spec.get("line_spacing") is not None:
            p.line_spacing = spec["line_spacing"]
        runs = spec.get("runs")
        if runs is None:
            runs = [(spec["text"], spec.get("size", 12), spec.get("bold", False),
                     spec.get("color", IVORY), spec.get("font", FONT), spec.get("spacing"))]
        for item in runs:
            text, size, bold, color, font = item[:5]
            spacing = item[5] if len(item) > 5 else None
            r = p.add_run()
            style_run(r, text, size, color, bold, font, spacing=spacing)
    return shp


def add_pill(slide, x, y, w, h, text, name, fill=PANEL, line=EDGE, color=JADE, size=11.5, bold=False):
    shp = add_rect(slide, x, y, w, h, fill, line, radius=0.5, name=name)
    tf = shp.text_frame
    tf.vertical_anchor = MSO_ANCHOR.MIDDLE
    tf.margin_left = Inches(0.05); tf.margin_right = Inches(0.05)
    tf.margin_top = Inches(0.02); tf.margin_bottom = Inches(0.02)
    p = tf.paragraphs[0]
    p.alignment = PP_ALIGN.CENTER
    r = p.add_run()
    style_run(r, text, size, color, bold)
    return shp


def new_slide():
    slide = prs.slides.add_slide(BLANK)
    bg = slide.background.fill
    bg.solid()
    bg.fore_color.rgb = BG
    return slide


def add_title(slide, idx, title, subtitle=None):
    add_text(slide, 0.97, 0.34, 6.0, 0.3,
             [{"text": "ENGINEPK · 机斗 · 1.1.0", "size": 10.5, "bold": True, "color": JADE, "spacing": 1.2}],
             name=f"s{idx}_kicker")
    add_rect(slide, 0.75, 0.72, 0.065, 0.5, JADE, None, radius=0.5)
    add_text(slide, 0.97, 0.6, 11.6, 0.72,
             [{"text": title, "size": 30, "bold": True, "color": IVORY}], name=f"s{idx}_title")
    if subtitle:
        add_text(slide, 0.97, 1.25, 11.6, 0.4,
                 [{"text": subtitle, "size": 13, "color": SOFT}], name=f"s{idx}_sub")


def add_chrome(slide, idx, total=10):
    add_text(slide, 0.75, 7.08, 3.0, 0.25,
             [{"text": "EnginePK · 机斗", "size": 8.5, "color": FAINT}])
    add_text(slide, 11.0, 7.08, 1.6, 0.25,
             [{"text": f"{idx:02d} / {total:02d}", "size": 8.5, "color": FAINT, "align": PP_ALIGN.RIGHT, "font": MONO}])


def add_picture(slide, path, x, y, w=None, h=None, name=None, line=EDGE):
    kwargs = {}
    if w is not None:
        kwargs["width"] = Inches(w)
    if h is not None:
        kwargs["height"] = Inches(h)
    pic = slide.shapes.add_picture(str(path), Inches(x), Inches(y), **kwargs)
    if name:
        pic.name = name
    if line is not None:
        pic.line.color.rgb = line
        pic.line.width = Pt(1.1)
    return pic


def plan(slide_idx, name, effect, duration=0.55, delay=0.0):
    ANIM.setdefault(str(slide_idx), []).append({
        "name": name, "effect": effect, "duration": duration, "delay": delay
    })


def notes(slide, text):
    slide.notes_slide.notes_text_frame.text = text


# ======================================================================
# Slide 1 — Cover
# ======================================================================
s = new_slide()
# faint concentric rings behind the icon
for d, col in [(5.45, RGBColor(16, 58, 49)), (4.5, RGBColor(21, 76, 63))]:
    ring = s.shapes.add_shape(MSO_SHAPE.OVAL, Inches(10.72 - d / 2), Inches(3.52 - d / 2), Inches(d), Inches(d))
    ring.fill.background()
    ring.line.color.rgb = col
    ring.line.width = Pt(1.3)
    ring.shadow.inherit = False

icon_big = add_picture(s, ROOT / "assets" / "icon.png", 9.36, 2.16, w=2.72, h=2.72, name="s1_icon", line=None)
add_text(s, 0.85, 0.68, 7.0, 0.36,
         [{"runs": [("ENGINEPK", 14, True, JADE, FONT_EN, 2.2), ("  ·  中国象棋引擎对战器", 12.5, False, SOFT, FONT)]}],
         name="s1_kicker")
title = add_text(s, 0.82, 1.78, 8.9, 1.15,
                 [{"runs": [("EnginePK", 58, True, IVORY, FONT_EN), ("  机斗", 54, True, JADE, FONT)]}],
                 name="s1_title")
sub = add_text(s, 0.86, 3.02, 8.8, 0.7,
               [{"text": "让中国象棋引擎，同台对决。", "size": 25, "bold": True, "color": IVORY}],
               name="s1_sub")
body = add_text(s, 0.88, 3.92, 8.6, 0.5,
                [{"text": "不用命令行，也能组织比赛、观看思考、复盘棋局。", "size": 16, "color": SOFT}],
                name="s1_body")
x = 0.86
for text, w in [("原生窗口", 1.55), ("UCI / UCCI", 1.62), ("Windows · Linux · macOS", 3.15)]:
    nm = f"s1_pill_{len(ANIM.get('1', []))}"
    add_pill(s, x, 5.35, w, 0.46, text, nm, fill=PANEL, line=EDGE, color=JADE, size=11.5)
    plan(1, nm, "zoom", 0.45)
    x += w + 0.22
add_text(s, 0.88, 6.62, 6.0, 0.3,
         [{"text": "介绍与使用  ·  录制视频用简明版", "size": 10, "color": FAINT}])
plan(1, "s1_icon", "zoom", 0.8)
plan(1, "s1_kicker", "fade", 0.45)
plan(1, "s1_title", "zoom", 0.7)
plan(1, "s1_sub", "wipe_right", 0.55)
plan(1, "s1_body", "fade", 0.5)
# reorder: title before kicker? Keep icon first then title etc; reorder manually
ANIM["1"] = [p for p in ANIM["1"] if p["name"] not in ("s1_title", "s1_sub", "s1_body")]
ANIM["1"] = [{"name": "s1_icon", "effect": "zoom", "duration": 0.8, "delay": 0},
             {"name": "s1_title", "effect": "fade", "duration": 0.65, "delay": 0},
             {"name": "s1_sub", "effect": "wipe_right", "duration": 0.55, "delay": 0},
             {"name": "s1_body", "effect": "fade", "duration": 0.5, "delay": 0}] + ANIM["1"]
notes(s, "大家好，这是 EnginePK，中文名机斗。它是一款跨平台的中国象棋引擎对战器：为引擎提供赛场、计时、裁判、思考展示和棋谱统计。今天用几分钟，带大家快速认识它、用好它。")

# ======================================================================
# Slide 2 — What is it
# ======================================================================
idx = 2
s = new_slide()
add_title(s, idx, "一句话认识 EnginePK", "它不生产引擎，它把引擎请上赛场。")
cards = [
    ("你提供", "自备引擎", "两个支持 UCI 或 UCCI 协议的中国象棋引擎文件。\n软件不内置引擎，也不附带权重。"),
    ("EnginePK 负责", "自动对战", "裁判、计时、棋规、开局、后台思考，全程自动运行。"),
    ("你得到", "数据与棋谱", "中文思考流、评估箭头、Elo 统计和可回放的棋谱。"),
]
for i, (label, heading, bodytext) in enumerate(cards):
    nm = f"s2_card{i+1}"
    add_card(s, 0.75 + i * 4.04, 2.05, 3.72, 3.28, [
        {"text": label, "size": 11.5, "bold": True, "color": JADE, "space_after": 12},
        {"text": heading, "size": 23, "bold": True, "color": IVORY, "space_after": 13},
        {"text": bodytext, "size": 12.5, "color": SOFT, "line_spacing": 1.25},
    ], nm, fill=PANEL if i != 1 else PANEL2)
    plan(idx, nm, "zoom", 0.55)
quote = add_card(s, 0.75, 5.78, 11.83, 0.82, [
    {"runs": [("就像把两位棋手请进赛场 —— ", 15, True, IVORY, FONT),
              ("你只需添加引擎，然后点下「开始对战」。", 15, False, JADE, FONT)],
     "align": PP_ALIGN.CENTER}
], f"s{idx}_quote", fill=PANEL2, line=None, anchor=MSO_ANCHOR.MIDDLE, margins=(0.3, 0.08, 0.3, 0.08))
plan(idx, f"s{idx}_quote", "fade", 0.6)
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "可以把它记成一句话：引擎是棋手，EnginePK 是赛场。你提供两个引擎文件，它负责让它们自动下棋，并输出思考、棋谱和统计。")

# ======================================================================
# Slide 3 — Interface
# ======================================================================
idx = 3
s = new_slide()
add_title(s, idx, "打开软件，你会看到什么", "以模拟器演示画面为例：四处关键区域，一眼就能找到。")
add_picture(s, ASSETS / "thinking_full.png", 0.75, 1.72, w=7.72, h=5.15, name=f"s{idx}_shot")
plan(idx, f"s{idx}_shot", "zoom", 0.75)
callouts = [
    ("①  顶栏与操作", "菜单、对局进度，以及开始 / 暂停 / 停止按钮。"),
    ("②  引擎与记录", "左侧添加和管理引擎，查看对局记录与历史棋谱。"),
    ("③  棋盘与局面", "实时同步对局局面；引擎思考时还会画出玉色首选着箭头（见后页）。"),
    ("④  思考面板", "中文推测步与 NPS，看懂引擎正在想什么。"),
]
for i, (headline, desc) in enumerate(callouts):
    nm = f"s3_call{i+1}"
    add_card(s, 8.72, 1.72 + i * 1.25, 3.84, 1.1, [
        {"text": headline, "size": 13.5, "bold": True, "color": JADE, "space_after": 4},
        {"text": desc, "size": 10.5, "color": SOFT, "line_spacing": 1.12},
    ], nm, fill=PANEL, line=EDGE, margins=(0.22, 0.13, 0.18, 0.08))
    plan(idx, nm, "wipe_left", 0.45)
add_text(s, 0.75, 6.9, 7.8, 0.2,
         [{"text": "截图：内置模拟器演示 · 墨玉主题（实际界面随主题与窗口大小略有不同）", "size": 8.5, "color": FAINT}])
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "这是软件的主界面。上方是菜单和对局控制；左侧是引擎列表、对局记录和棋谱工具；中间是棋盘；棋盘上的玉色箭头表示引擎当前最想走的一步。")

# ======================================================================
# Slide 4 — Three steps
# ======================================================================
idx = 4
s = new_slide()
add_title(s, idx, "三步开始对战", "第一次使用，准备好两个引擎文件就能开始。")
steps = [
    ("01", "添加引擎", "点击「＋ 添加引擎」，选择引擎可执行文件；软件会自动探测线程、Hash 与自带选项。"),
    ("02", "勾选并调整", "至少勾选两个引擎。按需要设置局时、加秒、步时、后台思考与开局方式。"),
    ("03", "开始对战", "点右上角「开始对战」。想暂停或提前结束，随时点「暂停」或「停止」。"),
]
for i, (num, heading, bodytext) in enumerate(steps):
    nm = f"s4_step{i+1}"
    add_card(s, 0.75 + i * 4.04, 1.95, 3.72, 3.58, [
        {"text": num, "size": 40, "bold": True, "color": JADE, "font": FONT_EN, "space_after": 8},
        {"text": heading, "size": 22, "bold": True, "color": IVORY, "space_after": 12},
        {"text": bodytext, "size": 13, "color": SOFT, "line_spacing": 1.28},
    ], nm, fill=PANEL if i != 1 else PANEL2, margins=(0.34, 0.28, 0.3, 0.2))
    plan(idx, nm, "zoom", 0.55)
tip = add_card(s, 0.75, 6.02, 11.83, 0.7, [
    {"runs": [("录制小技巧  ", 11.5, True, AMBER, FONT),
              ("第一次演示可把总盘数设为 1～2 盘并关闭后台思考，对局更快、更容易看清思考过程。", 12.5, False, IVORY, FONT)],
     "align": PP_ALIGN.LEFT}
], f"s{idx}_tip", fill=PANEL2, line=None, anchor=MSO_ANCHOR.MIDDLE, margins=(0.28, 0.05, 0.25, 0.05))
plan(idx, f"s{idx}_tip", "fade", 0.55)
add_chrome(s, idx)
for nm, e in [(f"s{idx}_title", "fade"), (f"s{idx}_sub", "fade")]:
    plan(idx, nm, e, 0.45)
notes(s, "开始对局只要三步：添加引擎、勾选并调整参数、点击开始。提醒一下：软件不内置引擎，第一次使用需要准备两个自己的引擎文件。")

# ======================================================================
# Slide 5 — During the game
# ======================================================================
idx = 5
s = new_slide()
add_title(s, idx, "对局中，重点看这三处", "不用懂协议和日志，也能看出引擎的思路。")
add_picture(s, ASSETS / "arrow_crop.png", 0.82, 1.68, h=4.76, w=4.45, name=f"s{idx}_arrow")
plan(idx, f"s{idx}_arrow", "zoom", 0.75)
features = [
    ("01", "中文思考流", "NPS × 推测步，例如“炮二平五 马8进7 …”，不用读原始 UCI 代码。"),
    ("02", "棋盘思考箭头", "玉色箭头实时指向引擎当前首选着；标题显示中文着法与搜索深度。"),
    ("03", "实时评估曲线", "红方视角的评分走势，谁优谁劣一眼可见；统计面板同步显示 Elo 与置信区间。"),
]
for i, (num, heading, bodytext) in enumerate(features):
    nm = f"s5_feat{i+1}"
    add_card(s, 5.35, 1.66 + i * 1.56, 7.2, 1.4, [
        {"runs": [(num + "   ", 14, True, JADE, FONT_EN), (heading, 16, True, IVORY, FONT)], "space_after": 4},
        {"text": bodytext, "size": 11.5, "color": SOFT, "line_spacing": 1.15},
    ], nm, fill=PANEL if i != 1 else PANEL2, margins=(0.28, 0.16, 0.24, 0.1))
    plan(idx, nm, "wipe_left", 0.5)
add_text(s, 0.85, 6.68, 11.7, 0.3,
         [{"text": "箭头只在前台思考时显示；走子、暂停、停止或终局后立即清除，后台思考不会误画在真实棋盘上。", "size": 10, "color": MUTED}])
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "对局时重点看三个地方：左边是中文思考流，棋盘上的玉色箭头表示引擎当前的首选着，新版还加入了实时评估曲线。暂停、停止或走子之后，旧箭头会立刻清除，不会误导你。")

# ======================================================================
# Slide 6 — Batch statistics
# ======================================================================
idx = 6
s = new_slide()
add_title(s, idx, "批量测试，让强弱有数", "连续跑一批对局，Elo、置信区间和 SPRT 自动算好。")
add_picture(s, ASSETS / "stats_crop.png", 1.25, 1.62, w=10.83, h=4.91, name=f"s{idx}_shot")
plan(idx, f"s{idx}_shot", "zoom", 0.75)
chips = [("Elo 差 + 95% 置信区间", 3.55), ("LOS 胜率优势概率", 2.95), ("SPRT 自动提前停止", 3.15)]
x = 0.9
for i, (text, w) in enumerate(chips):
    nm = f"s6_chip{i+1}"
    add_pill(s, x, 6.61, w, 0.4, text, nm, fill=JADE_DIM, line=None, color=JADE, size=10.8, bold=True)
    plan(idx, nm, "fade", 0.4)
    x += w + 0.26
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "如果想知道两个引擎到底谁更强，就多跑几盘。统计面板会给出 Elo 差、置信区间、胜率优势概率，还支持 SPRT：达到判定边界时自动提前结束，节省测试时间。")

# ======================================================================
# Slide 7 — Records & resume
# ======================================================================
idx = 7
s = new_slide()
add_title(s, idx, "下完能复盘，关掉还能续下", "每一盘都留下完整棋谱；重新打开软件，进度还在。")
add_picture(s, ASSETS / "preview_crop.png", 0.95, 1.68, h=5.02, w=3.83, name=f"s{idx}_preview")
plan(idx, f"s{idx}_preview", "zoom", 0.75)
records = [
    ("棋谱自动归档", "每盘同时导出 PGN、TXT、JSON，按红胜 / 黑胜 / 和棋分目录保存。"),
    ("评估曲线 + 逐步复盘", "点击中文着法跳转、自动播放；曲线标出最大转折点，一键回看关键一步。"),
    ("续下上次对局", "关闭再打开，顶部会提示“继续上次对局”，从下一盘接着下完剩余盘次。"),
]
for i, (heading, bodytext) in enumerate(records):
    nm = f"s7_feat{i+1}"
    add_card(s, 5.25, 1.68 + i * 1.56, 7.3, 1.4, [
        {"text": heading, "size": 16.5, "bold": True, "color": JADE, "space_after": 4},
        {"text": bodytext, "size": 11.5, "color": SOFT, "line_spacing": 1.15},
    ], nm, fill=PANEL if i != 1 else PANEL2, margins=(0.28, 0.16, 0.24, 0.1))
    plan(idx, nm, "wipe_left", 0.5)
add_text(s, 5.28, 6.52, 7.3, 0.3,
         [{"text": "左侧「历史棋谱」直接列出归档文件；任何一局都能打开预览。", "size": 10, "color": MUTED}])
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "每盘结束都会自动保存棋谱。点开历史棋谱，可以逐步回放、看评估曲线、跳到关键转折点。如果一盘还没下完就关闭软件，重新打开后还能选择继续上次对局。")

# ======================================================================
# Slide 8 — More highlights
# ======================================================================
idx = 8
s = new_slide()
add_title(s, idx, "还有这些顺手的能力", "从引擎接入到出问题排查，都替你想到了。")
extras = [
    ("协议", "UCI + UCCI 都能上场", "添加引擎时直接选择协议；探测、对战、思考信息一条龙。"),
    ("开局", "开局库 / 随机开局", "支持文本开局库与随机 N 步开局，按盘号可复现，续赛不跑偏。"),
    ("诊断", "引擎日志与崩溃诊断", "每盘日志落盘；超时、崩溃或非法着自动生成诊断报告，可一键打开。"),
    ("体验", "四主题 · 七语言 · 七棋规", "墨玉 / 夜蓝 / 朱砂 / 宣纸；简中、英、日、韩、越、泰、俄。"),
]
for i, (tag, heading, bodytext) in enumerate(extras):
    col = i % 2
    row = i // 2
    nm = f"s8_card{i+1}"
    add_card(s, 0.75 + col * 6.08, 1.85 + row * 2.38, 5.78, 2.1, [
        {"runs": [(tag, 11, True, JADE, FONT), ("   /   亮点", 9.5, False, MUTED, FONT)], "space_after": 6},
        {"text": heading, "size": 19, "bold": True, "color": IVORY, "space_after": 7},
        {"text": bodytext, "size": 11.5, "color": SOFT, "line_spacing": 1.15},
    ], nm, fill=PANEL if i % 2 == 0 else PANEL2, margins=(0.3, 0.2, 0.28, 0.14))
    plan(idx, nm, "zoom", 0.5)
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "除了对战和复盘，它还同时支持 UCI 和 UCCI 协议，提供开局库与随机开局、引擎日志和崩溃诊断，也有多套主题、多种语言和七套简化棋规。")

# ======================================================================
# Slide 9 — Download & install
# ======================================================================
idx = 9
s = new_slide()
add_title(s, idx, "下载与安装", "按你的系统选择安装包；所有版本都在 GitHub Releases。")
platforms = [
    ("Windows", "解压即用", ".zip · 解压后双击 enginepk-gui.exe\nCLI：同目录的 enginepk.exe"),
    ("Linux", "安装包 / 通用包", ".deb（apt install）· .rpm（dnf install）\n也提供 .tar.gz 通用压缩包"),
    ("macOS", "拖进 Applications", ".dmg · 打开后拖入 Applications\n也提供 .tar.gz 通用压缩包"),
]
for i, (label, heading, bodytext) in enumerate(platforms):
    nm = f"s9_card{i+1}"
    add_card(s, 0.75 + i * 4.04, 1.88, 3.72, 2.72, [
        {"text": label, "size": 14, "bold": True, "color": JADE, "font": FONT_EN, "space_after": 8},
        {"text": heading, "size": 19, "bold": True, "color": IVORY, "space_after": 10},
        {"text": bodytext, "size": 11.2, "color": SOFT, "line_spacing": 1.25},
    ], nm, fill=PANEL if i != 1 else PANEL2, margins=(0.3, 0.24, 0.26, 0.15))
    plan(idx, nm, "zoom", 0.55)
link = add_card(s, 0.75, 4.95, 11.83, 0.9, [
    {"runs": [("下载与文档   ", 12, True, JADE, FONT),
              ("github.com/Gumingjie0312/EnginePK/releases", 20, True, IVORY, FONT_EN)],
     "align": PP_ALIGN.CENTER}
], f"s{idx}_link", fill=JADE_DIM, line=EDGE, anchor=MSO_ANCHOR.MIDDLE, margins=(0.3, 0.08, 0.3, 0.08))
plan(idx, f"s{idx}_link", "zoom", 0.55)
add_text(s, 0.95, 6.08, 11.45, 0.6,
         [{"text": "需要自备引擎文件：软件不内置引擎、权重或开局库。支持 Windows / Linux / macOS。", "size": 12.5, "color": SOFT, "align": PP_ALIGN.CENTER}])
add_chrome(s, idx)
plan(idx, f"s{idx}_title", "fade", 0.45)
plan(idx, f"s{idx}_sub", "fade", 0.4)
notes(s, "下载地址在屏幕上方：GitHub Releases。Windows 是 zip，解压就能用；Linux 提供 deb、rpm 和 tar.gz；macOS 提供 dmg 和 tar.gz。同样提醒：需要自己准备引擎文件。")

# ======================================================================
# Slide 10 — Closing
# ======================================================================
s = new_slide()
for d, col in [(5.1, RGBColor(16, 61, 51)), (4.2, RGBColor(21, 80, 66))]:
    ring = s.shapes.add_shape(MSO_SHAPE.OVAL, Inches(6.667 - d / 2), Inches(2.25 - d / 2), Inches(d), Inches(d))
    ring.fill.background()
    ring.line.color.rgb = col
    ring.line.width = Pt(1.2)
    ring.shadow.inherit = False
add_picture(s, ROOT / "assets" / "icon.png", 6.0, 1.58, w=1.32, h=1.32, name="s10_icon", line=None)
add_text(s, 1.0, 2.95, 11.333, 1.55, [
    {"text": "盘已摆好，", "size": 38, "bold": True, "color": IVORY, "align": PP_ALIGN.CENTER, "space_after": 3, "line_spacing": 1.05},
    {"text": "请你的引擎入座。", "size": 38, "bold": True, "color": JADE, "align": PP_ALIGN.CENTER, "line_spacing": 1.05},
], name="s10_title")
add_text(s, 1.0, 4.76, 11.333, 0.4,
         [{"text": "EnginePK 机斗 · 开源 MIT · Windows / Linux / macOS", "size": 13.5, "color": SOFT, "align": PP_ALIGN.CENTER}],
         name="s10_sub")
add_pill(s, 3.72, 5.42, 5.9, 0.6, "github.com/Gumingjie0312/EnginePK", "s10_link", fill=JADE, line=None, color=DARK, size=15.5, bold=True)
add_text(s, 1.0, 6.28, 11.333, 0.3,
         [{"text": "谢谢观看 · 欢迎 Star 与反馈", "size": 11, "color": MUTED, "align": PP_ALIGN.CENTER}])
for p in [
    {"name": "s10_icon", "effect": "zoom", "duration": 0.8, "delay": 0},
    {"name": "s10_title", "effect": "fade", "duration": 0.7, "delay": 0},
    {"name": "s10_sub", "effect": "fade", "duration": 0.5, "delay": 0},
    {"name": "s10_link", "effect": "zoom", "duration": 0.55, "delay": 0},
]:
    plan(10, p["name"], p["effect"], p["duration"], p["delay"])
notes(s, "好了，以上就是 EnginePK 的快速介绍。盘已摆好，欢迎下载体验，把你的引擎请上赛场。谢谢观看！")

# Save base deck + animation plan
for key, items in list(ANIM.items()):
    def rank(item):
        if item["name"].endswith("_title"):
            return 0
        if item["name"].endswith("_sub"):
            return 1
        return 2
    ANIM[key] = sorted(items, key=rank)
# Smooth fade slide transitions for video recording.
for slide in prs.slides:
    sld = slide._element
    if sld.find(qn("p:transition")) is None:
        transition = etree.Element(qn("p:transition"))
        transition.set("spd", "med")
        etree.SubElement(transition, qn("p:fade"))
        anchor = sld.find(qn("p:extLst"))
        if anchor is not None:
            anchor.addprevious(transition)
        else:
            sld.append(transition)
prs.save(OUT)
PLAN_OUT.write_text(json.dumps(ANIM, ensure_ascii=False, indent=2), encoding="utf-8")
print("saved", OUT, "slides", len(prs.slides.__iter__.__self__._sldIdLst))
print("plan", PLAN_OUT)
