//! 轻量界面多语言：简体中文（zh-CN）与 English（en-US）。
//! 只用于窗口的用户界面；配置字段、JSONL 事件和 UCI 协议保持稳定英文代码。

use crate::variant::RuleSet;
use std::sync::atomic::{AtomicU8, Ordering};

pub const ZH_CN: &str = "zh-CN";
pub const EN_US: &str = "en-US";
pub const LANGUAGES: [(&str, &str); 7] = [
    (ZH_CN, "简体中文"),
    (EN_US, "English"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
    ("vi-VN", "Tiếng Việt"),
    ("th-TH", "ไทย"),
    ("ru-RU", "Русский"),
];

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_language(code: &str) {
    let value = LANGUAGES
        .iter()
        .position(|(lang, _)| lang.eq_ignore_ascii_case(code))
        .or_else(|| code.eq_ignore_ascii_case("en").then_some(1))
        .unwrap_or(0) as u8;
    CURRENT.store(value, Ordering::Relaxed);
}

pub fn is_en() -> bool {
    CURRENT.load(Ordering::Relaxed) == 1
}

pub fn language_code() -> &'static str {
    LANGUAGES
        .get(CURRENT.load(Ordering::Relaxed) as usize)
        .map(|(code, _)| *code)
        .unwrap_or(ZH_CN)
}

/// 选择当前语言的短文本。
pub fn t(zh: &'static str, en: &'static str) -> &'static str {
    match CURRENT.load(Ordering::Relaxed) {
        0 => zh,
        1 => en,
        lang => lookup(en, lang).unwrap_or(en),
    }
}

/// 用于带格式参数的字符串。
pub fn pick(zh: String, en: String) -> String {
    match CURRENT.load(Ordering::Relaxed) {
        0 => zh,
        1 => en,
        lang => lookup(&en, lang).unwrap_or(&en).to_string(),
    }
}

fn lookup(en: &str, lang_index: u8) -> Option<&'static str> {
    let column = (lang_index as usize).checked_sub(1)?;
    if column >= 6 {
        return None;
    }
    TRANSLATIONS
        .iter()
        .find(|row| row.0 == en)
        .map(|row| match column {
            1 => row.1, // ja
            2 => row.2, // ko
            3 => row.3, // vi
            4 => row.4, // th
            5 => row.5, // ru
            _ => row.0,
        })
}

/// 核心界面词条：en、日本語、한국어、Tiếng Việt、ไทย、Русский。
/// 未列出的长说明/动态提示在其余语言下回退英文。
const TRANSLATIONS: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("Engines", "エンジン", "엔진", "Động cơ", "เอนจิน", "Движки"),
    ("Match", "対局", "대국", "Ván đấu", "การแข่งขัน", "Партия"),
    ("Records", "棋譜", "기보", "Biên bản", "บันทึกเกม", "Записи"),
    ("Board", "盤面", "반상", "Bàn cờ", "กระดาน", "Доска"),
    ("Theme", "テーマ", "테마", "Giao diện", "ธีม", "Тема"),
    ("Modules", "モジュール", "모듈", "Mô-đun", "โมดูล", "Модули"),
    (
        "System",
        "システム",
        "시스템",
        "Hệ thống",
        "ระบบ",
        "Система",
    ),
    (
        "Ready",
        "準備完了",
        "준비 완료",
        "Sẵn sàng",
        "พร้อมแล้ว",
        "Готово",
    ),
    (
        "Preparing engines",
        "エンジン準備中",
        "엔진 준비 중",
        "Đang chuẩn bị động cơ",
        "กำลังเตรียมเอนจิน",
        "Подготовка движков",
    ),
    (
        "Playing",
        "対局中",
        "대국 중",
        "Đang thi đấu",
        "กำลังเล่น",
        "Идёт партия",
    ),
    (
        "Pausing…",
        "一時停止中…",
        "일시정지 중…",
        "Đang tạm dừng…",
        "กำลังหยุดชั่วคราว…",
        "Пауза…",
    ),
    (
        "Paused",
        "一時停止",
        "일시정지",
        "Đã tạm dừng",
        "หยุดชั่วคราว",
        "Пауза",
    ),
    (
        "Stopping…",
        "停止中…",
        "중지 중…",
        "Đang dừng…",
        "กำลังหยุด…",
        "Остановка…",
    ),
    (
        "Finished",
        "対局終了",
        "대국 종료",
        "Đã kết thúc",
        "จบการแข่งขัน",
        "Завершено",
    ),
    (
        "Start Match",
        "対局開始",
        "대국 시작",
        "Bắt đầu trận",
        "เริ่มแข่งขัน",
        "Начать партию",
    ),
    ("Stop", "停止", "중지", "Dừng", "หยุด", "Стоп"),
    (
        "Pause",
        "一時停止",
        "일시정지",
        "Tạm dừng",
        "หยุดชั่วคราว",
        "Пауза",
    ),
    ("Resume", "再開", "계속", "Tiếp tục", "เล่นต่อ", "Продолжить"),
    (
        "Add and select at least 2 engines",
        "2つ以上のエンジンを追加して選択してください",
        "엔진을 2개 이상 추가하고 선택하세요",
        "Thêm và chọn ít nhất 2 động cơ",
        "เพิ่มและเลือกเอนจินอย่างน้อย 2 รายการ",
        "Добавьте и выберите минимум 2 движка",
    ),
    (
        "Engines & Parameters",
        "エンジンと設定",
        "엔진 및 매개변수",
        "Động cơ & tham số",
        "เอนจินและการตั้งค่า",
        "Движки и параметры",
    ),
    (
        "Thinking",
        "思考",
        "사고 과정",
        "Suy nghĩ",
        "การคิด",
        "Размышления",
    ),
    (
        "Match History",
        "対局記録",
        "대국 기록",
        "Lịch sử ván đấu",
        "ประวัติการแข่งขัน",
        "История партий",
    ),
    (
        "Import & Cloud DB",
        "棋譜読込とクラウド",
        "기보 가져오기 및 클라우드",
        "Nhập & cơ sở đám mây",
        "นำเข้าและคลาวด์",
        "Импорт и облако",
    ),
    (
        "Unknown module",
        "不明なモジュール",
        "알 수 없는 모듈",
        "Mô-đun không xác định",
        "โมดูลที่ไม่รู้จัก",
        "Неизвестный модуль",
    ),
    (
        "Chinese (simplified)",
        "中国ルール（簡略）",
        "중국 규칙(간략)",
        "Luật Trung Quốc (rút gọn)",
        "กฎจีน (แบบย่อ)",
        "Китайские (упрощ.)",
    ),
    (
        "Asian (simplified)",
        "アジアルール（簡略）",
        "아시아 규칙(간략)",
        "Luật Châu Á (rút gọn)",
        "กฎเอเชีย (แบบย่อ)",
        "Азиатские (упрощ.)",
    ),
    (
        "TianTian rules (simplified)",
        "天天象棋ルール（簡略）",
        "톈톈 샹치 규칙(간략)",
        "Luật TianTian (rút gọn)",
        "กฎ TianTian (แบบย่อ)",
        "Правила TianTian (упрощ.)",
    ),
    (
        "World (simplified)",
        "世界ルール（簡略）",
        "세계 규칙(간략)",
        "Luật Thế giới (rút gọn)",
        "กฎโลก (แบบย่อ)",
        "Мировые (упрощ.)",
    ),
    (
        "Computer (simplified)",
        "コンピュータ競技規則（簡略）",
        "컴퓨터 경기 규칙(간략)",
        "Luật thi đấu máy tính (rút gọn)",
        "กฎคอมพิวเตอร์ (แบบย่อ)",
        "Компьютерные (упрощ.)",
    ),
    (
        "No perpetual check",
        "長将のみ禁止（簡略）",
        "장장만 금지(간략)",
        "Chỉ cấm chiếu dài (rút gọn)",
        "ห้ามรุกต่อเนื่องเท่านั้น (แบบย่อ)",
        "Только запрет вечного шаха (упрощ.)",
    ),
    (
        "No repetition ruling",
        "循環判定なし（簡略）",
        "순환 판정 없음(간략)",
        "Không xét lặp thế (rút gọn)",
        "ไม่ตัดสินการซ้ำ (แบบย่อ)",
        "Без оценки повторов (упрощ.)",
    ),
    ("Chinese", "中国", "중국", "Trung Quốc", "จีน", "Китайские"),
    ("Asian", "アジア", "아시아", "Châu Á", "เอเชีย", "Азиатские"),
    (
        "TianTian",
        "天天象棋",
        "톈톈",
        "TianTian",
        "TianTian",
        "TianTian",
    ),
    ("World", "世界", "세계", "Thế giới", "โลก", "Мировые"),
    (
        "Computer",
        "コンピュータ",
        "컴퓨터",
        "Máy tính",
        "คอมพิวเตอร์",
        "Компьютерные",
    ),
    (
        "No-check",
        "長将のみ禁止",
        "장장 금지",
        "Cấm chiếu dài",
        "ห้ามรุกต่อเนื่อง",
        "Без вечного шаха",
    ),
    (
        "No ruling",
        "循環判定なし",
        "순환 판정 없음",
        "Không xét lặp",
        "ไม่ตัดสินการซ้ำ",
        "Без оценки повторов",
    ),
    ("Games", "対局数", "대국 수", "Số ván", "จำนวนเกม", "Партии"),
    ("Rule set", "棋規", "규칙", "Luật chơi", "ชุดกฎ", "Правила"),
    (
        "Base time (s)",
        "持ち時間（秒）",
        "기본 시간(초)",
        "Thời gian gốc (giây)",
        "เวลาพื้นฐาน (วิ)",
        "Основное время (с)",
    ),
    (
        "Increment (s)",
        "加算（秒）",
        "증가 시간(초)",
        "Cộng thêm (giây)",
        "เวลาเพิ่ม (วิ)",
        "Добавка (с)",
    ),
    (
        "Move time (s)",
        "1手制限（秒）",
        "수당 제한(초)",
        "Giới hạn nước (giây)",
        "เวลาต่อครั้ง (วิ)",
        "Время на ход (с)",
    ),
    (
        "Ponder",
        "先読み",
        "예측 탐색",
        "Suy nghĩ trước",
        "คิดล่วงหน้า",
        "Обдумывание",
    ),
    (
        "Swap colors each game",
        "毎局先後を入れ替え",
        "매 대국 선후 교대",
        "Đổi màu mỗi ván",
        "สลับสีทุกเกม",
        "Менять цвета каждый раз",
    ),
    (
        "Interface language / 界面语言",
        "言語 / 言語",
        "언어 / 語言",
        "Ngôn ngữ / 語言",
        "ภาษา / 語言",
        "Язык / 語言",
    ),
    (
        "Prevent device sleep",
        "スリープを防止",
        "절전 모드 방지",
        "Ngăn thiết bị ngủ",
        "ป้องกันอุปกรณ์หลับ",
        "Не давать устройству засыпать",
    ),
    (
        "Status: disabled",
        "状態：無効",
        "상태: 꺼짐",
        "Trạng thái: tắt",
        "สถานะ: ปิด",
        "Статус: выключено",
    ),
    (
        "Status: enabled (active while this window is open)",
        "状態：有効（このウィンドウを開いている間）",
        "상태: 켜짐(창이 열려 있는 동안)",
        "Trạng thái: bật (khi cửa sổ đang mở)",
        "สถานะ: เปิด (ขณะหน้าต่างนี้เปิดอยู่)",
        "Статус: включено (пока окно открыто)",
    ),
    (
        "Engines & parameters settings",
        "エンジン設定",
        "엔진 설정",
        "Cài đặt động cơ",
        "ตั้งค่าเอนจิน",
        "Настройки движков",
    ),
    (
        "Engine parameters",
        "エンジン設定",
        "엔진 매개변수",
        "Tham số động cơ",
        "การตั้งค่าเอนจิน",
        "Параметры движка",
    ),
    (
        "+ Add engine",
        "+ エンジン追加",
        "+ 엔진 추가",
        "+ Thêm động cơ",
        "+ เพิ่มเอนจิน",
        "+ Добавить движок",
    ),
    (
        "+ Add engine…",
        "+ エンジン追加…",
        "+ 엔진 추가…",
        "+ Thêm động cơ…",
        "+ เพิ่มเอนจิน…",
        "+ Добавить движок…",
    ),
    ("Probe", "検出", "탐색", "Dò tìm", "ตรวจหา", "Определить"),
    ("Remove", "削除", "제거", "Xóa", "ลบ", "Удалить"),
    (
        "No engines yet",
        "エンジン未登録",
        "엔진 없음",
        "Chưa có động cơ",
        "ยังไม่มีเอนจิน",
        "Движков пока нет",
    ),
    ("Play", "対局", "대국", "Chơi", "เดิน", "Играть"),
    ("Edit", "編集", "편집", "Sửa", "แก้ไข", "Править"),
    (
        "Undo",
        "戻す",
        "실행 취소",
        "Hoàn tác",
        "ย้อนกลับ",
        "Отменить",
    ),
    ("Reset", "初期化", "초기화", "Đặt lại", "รีเซ็ต", "Сбросить"),
    (
        "Set as start",
        "開始局面に設定",
        "시작局面으로 설정",
        "Đặt làm thế đầu",
        "ตั้งเป็นตำแหน่งเริ่มต้น",
        "Сделать начальной",
    ),
    (
        "Clear start",
        "開始局面を解除",
        "시작局面 해제",
        "Xóa thế đầu",
        "ล้างตำแหน่งเริ่มต้น",
        "Сбросить начальную",
    ),
    ("Copy", "コピー", "복사", "Sao chép", "คัดลอก", "Копировать"),
    (
        "Current FEN",
        "現在の FEN",
        "현재 FEN",
        "FEN hiện tại",
        "FEN ปัจจุบัน",
        "Текущий FEN",
    ),
    (
        "Live sync",
        "ライブ同期",
        "실시간 동기화",
        "Đồng bộ trực tiếp",
        "ซิงก์สด",
        "Синхронизация",
    ),
    (
        "Free play",
        "自由対局",
        "자유 대국",
        "Đấu tự do",
        "เล่นอิสระ",
        "Свободная игра",
    ),
    (
        "Position editor",
        "局面編集",
        "局面 편집",
        "Trình sửa thế cờ",
        "แก้ไขตำแหน่ง",
        "Редактор позиции",
    ),
    (
        "Red to move",
        "先手（赤）の番",
        "홍방 차례",
        "Đỏ đi",
        "แดงเดิน",
        "Ход красных",
    ),
    (
        "Black to move",
        "後手（黒）の番",
        "흑방 차례",
        "Đen đi",
        "ดำเดิน",
        "Ход чёрных",
    ),
    ("Check!", "王手！", "장군!", "Chiếu!", "รุก!", "Шах!"),
    (
        "Red engine",
        "赤エンジン",
        "홍방 엔진",
        "Động cơ Đỏ",
        "เอนจินแดง",
        "Движок красных",
    ),
    (
        "Black engine",
        "黒エンジン",
        "흑방 엔진",
        "Động cơ Đen",
        "เอนจินดำ",
        "Движок чёрных",
    ),
    (
        "Waiting",
        "待機中",
        "대기 중",
        "Đang chờ",
        "กำลังรอ",
        "Ожидание",
    ),
    (
        "Searching",
        "思考中",
        "탐색 중",
        "Đang tính",
        "กำลังค้นหา",
        "Поиск",
    ),
    (
        "Pondering",
        "先読み中",
        "예측 탐색 중",
        "Đang nghĩ trước",
        "กำลังคิดล่วงหน้า",
        "Обдумывание",
    ),
    (
        "Start: standard initial position",
        "開始：標準初期局面",
        "시작: 표준 초기 배치",
        "Bắt đầu: thế cờ chuẩn",
        "เริ่ม: ตำแหน่งเริ่มต้นมาตรฐาน",
        "Старт: стандартная позиция",
    ),
    (
        "Start: custom position",
        "開始：カスタム局面",
        "시작: 사용자 배치",
        "Bắt đầu: thế cờ tùy chỉnh",
        "เริ่ม: ตำแหน่งกำหนดเอง",
        "Старт: своя позиция",
    ),
    (
        "Import file…",
        "ファイルを読込…",
        "파일 가져오기…",
        "Nhập tệp…",
        "นำเข้าไฟล์…",
        "Импорт файла…",
    ),
    (
        "Import many…",
        "まとめて読込…",
        "여러 개 가져오기…",
        "Nhập nhiều tệp…",
        "นำเข้าหลายไฟล์…",
        "Импорт нескольких…",
    ),
    (
        "Clear list",
        "リスト消去",
        "목록 지우기",
        "Xóa danh sách",
        "ล้างรายการ",
        "Очистить список",
    ),
    (
        "Query board",
        "盤面を検索",
        "반상 조회",
        "Truy vấn bàn cờ",
        "ค้นหากระดาน",
        "Запросить доску",
    ),
    (
        "Filter imported",
        "取込局面を絞込",
        "가져온局面 필터",
        "Lọc thế đã nhập",
        "กรองตำแหน่งที่นำเข้า",
        "Фильтр импортированных",
    ),
    (
        "Score gap threshold",
        "点差しきい値",
        "점수차 임계값",
        "Ngưỡng chênh điểm",
        "เกณฑ์ผลต่างคะแนน",
        "Порог разницы оценки",
    ),
    ("Close", "閉じる", "닫기", "Đóng", "ปิด", "Закрыть"),
];

pub fn module_label(id: &str) -> &'static str {
    match id {
        "engines" => t("引擎与参数", "Engines & Parameters"),
        "board" => t("棋盘", "Board"),
        "thoughts" => t("思考过程", "Thinking"),
        "history" => t("对局记录", "Match History"),
        "records" => t("棋谱导入与云库", "Import & Cloud DB"),
        "league" => t("引擎联赛", "Engine League"),
        "stats" => t("批量测试统计", "Batch Statistics"),
        "diagnostics" => t("引擎日志与诊断", "Engine Logs & Diagnostics"),
        _ => t("未知模块", "Unknown module"),
    }
}

pub fn rule_label(rule: RuleSet) -> &'static str {
    match rule {
        RuleSet::Chinese => t("中规（简化）", "Chinese (simplified)"),
        RuleSet::Asian => t("亚规（简化）", "Asian (simplified)"),
        RuleSet::TianTian => t("天天象棋规则（简化）", "TianTian rules (simplified)"),
        RuleSet::World => t("世规（简化）", "World (simplified)"),
        RuleSet::Computer => t("程序竞赛规（简化）", "Computer (simplified)"),
        RuleSet::AllowChase => t("只禁长将（简化）", "No perpetual check"),
        RuleSet::NoJudgement => t("不判循环（简化）", "No repetition ruling"),
    }
}

pub fn rule_short(rule: RuleSet) -> &'static str {
    match rule {
        RuleSet::Chinese => t("中规", "Chinese"),
        RuleSet::Asian => t("亚规", "Asian"),
        RuleSet::TianTian => t("天天象棋", "TianTian"),
        RuleSet::World => t("世规", "World"),
        RuleSet::Computer => t("程序竞赛规", "Computer"),
        RuleSet::AllowChase => t("只禁长将", "No-check"),
        RuleSet::NoJudgement => t("不判循环", "No ruling"),
    }
}

pub fn rule_summary(rule: RuleSet) -> &'static str {
    match rule {
        RuleSet::Chinese => t(
            "同一局面第三次出现时裁决：长将 / 将捉循环 > 长捉 > 闲。循环内每步都捉（可捉不同子）即长捉；责任重者负，同等判和。",
            "Third occurrence decides: perpetual check / check-chase > perpetual chase > idle. A side that chases on every move of the loop loses; equal responsibility is a draw.",
        ),
        RuleSet::Asian => t(
            "同一局面第二次出现即可处罚单方长将或长捉同一子；一将一捉、轮捉不同子允许；未决出时第三次重复判和。",
            "The second occurrence can penalize one-sided perpetual check or chasing one fixed piece. Mixed check-chase and chasing different pieces are allowed; otherwise the third occurrence is a draw.",
        ),
        RuleSet::TianTian => t(
            "参考天天象棋官方棋规（简化）：单方一子长将限 6 回合、两子 12、三子及以上 18；长捉同一子限 6 回合；一子将捉交替限 12、多子交替限 18。双方互长将或互长捉同一子满 6 次判和；非将非捉局面第 5 次出现判和；无进攻子力和 60 回合自然限着判和；总 400 步判和。实际为确定性简化裁决，不是腾讯官方裁判器。",
            "Simplified from Tencent's public TianTian rules: one checking piece may check 6 times, two 12, three or more 18; chasing one fixed piece is limited to 6; one-piece check/chase alternation to 12 and multi-piece to 18. Mutual 6 checks or mutual 6 chases of one piece are draws; a quiet position appearing a fifth time is a draw; no attacking material, 60 quiet moves, or 400 total plies draw. Deterministic simplified arbitration, not Tencent's official referee.",
        ),
        RuleSet::World => t(
            "世界象棋规则（简化）：第三次重复才裁决；只处罚纯长将、或每步都捉同一枚棋子的长捉；一将一捉等允许。",
            "World rules (simplified): decide on the third occurrence; only pure perpetual check or chasing the same piece every move is penalized. Mixed check-chase is allowed.",
        ),
        RuleSet::Computer => t(
            "程序竞赛约定（简化）：第三次重复；纯长将 > 纯长捉 > 将捉混合循环 / 一将一捉 > 闲；责任重者负，同等判和。",
            "Computer convention (simplified): third occurrence; pure perpetual check > pure perpetual chase > mixed check-chase > idle. The heavier offender loses; equal is a draw.",
        ),
        RuleSet::AllowChase => t(
            "只禁止单方长将（第二次出现即可处罚）；长捉及其他循环允许，第三次重复判和。",
            "Only one-sided perpetual check is penalized at the second occurrence; chasing and other loops are allowed and draw on the third occurrence.",
        ),
        RuleSet::NoJudgement => t(
            "不判长将、长捉等循环责任；重复不直接判和，直到 60 回合自然限着或安全步数上限。",
            "No repetition responsibility is judged; play continues until the 60-move rule or the safety ply limit.",
        ),
    }
}
