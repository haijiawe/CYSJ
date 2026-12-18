"""CYSJ 初始配置重构：世界树世界书、场景卡与角色卡统一结构。

备份原文件到 backups/config-before-refactor-<stamp>/ 后再写入。
"""
from __future__ import annotations

import json
import shutil
from datetime import datetime
from pathlib import Path

DATA = Path(r"E:\GitHub\CYSJ\data")
BACKUPS = Path(r"E:\GitHub\CYSJ\backups")
STAMP = datetime.now().strftime("%Y%m%d-%H%M%S")
BACKUP = BACKUPS / f"config-before-refactor-{STAMP}"

ERAS = {
    "荒古时代": {
        "tree": """荒古时代
├─ 天穹：星骨裂缝 / 无角巨兽游荡的云层
├─ 人族部落：赤岩部（山地猎手）· 白鹿部（巫祝传承）· 灰河部（渔猎）
├─ 黑潮教：海边祭坛 / 活人献祭 / 骨钉与潮汐仪式
├─ 核心地点：星坠湖（白泽沉眠）、龙骨峡（巨兽遗骸）、赤岩祭坛
├─ 力量体系：兽魂契约 → 契兽进化 → 星骨改写法则
└─ 开局舞台：龙骨峡营地 → 星坠湖祭坛（可扩展：黑潮海祭、灰河渡口）""",
        "roles": "岚（白鹿部巫女，傲娇/记忆代价）、砺（赤岩部猎手，热血/认大哥）；主角金手指「万兽图鉴」。",
    },
    "修仙时代": {
        "tree": """修仙时代
├─ 正道：太玄剑宗（云海山门 / 戒律堂 / 丹房 / 坠仙崖 / 天门遗址）
├─ 魔道：幽冥魔宗（魔修卧底 / 灵脉枯竭真相）
├─ 凡俗：无灵城（井水发苦、十年一空）
├─ 中立：药王谷（赊账押寿元）· 天机阁（卖消息）
├─ 力量体系：境界资源分配 → 词条模拟器 → 道侣契 / 禁术
└─ 开局舞台：云海山门夜巡 → 丹房炸炉 → 灯楼后·旧丹房 / 焦炉廊 / 东廊灯影台""",
        "roles": "沈照微（太玄大师姐/幽冥圣女，冷厉/资源式关心）、陆无咎（内门首席，讲规矩/迷弟）；配角何守拙、周铁栓、孙照白、赵怀灯。主角金手指「词条模拟器」。",
    },
    "现代": {
        "tree": """现代
├─ 表世界：临江路 44 号便利店（夜班 / 冰柜 / 后楼梯间）
├─ 里世界：每天 4:44 的「缝隙」与怪谈
├─ 异常管理局：周砚所在的官方收容机构（压新闻 / 消记忆）
├─ 其他势力：深夜电台、怪谈互助会、失踪者家属
├─ 力量体系：怪谈收容系统（识别弱点 → 收容得积分 → 兑换异能）
└─ 开局舞台：4:44 的停电 → 便利店后楼梯间（可扩展：深夜电台、旧居民楼）""",
        "roles": "时雨（冰柜里的失忆怪谈少女，直球/吃货）、周砚（异常管理局调查员，毒舌/怕鬼硬撑）；主角金手指「怪谈收容系统」。",
    },
    "未来时代": {
        "tree": """未来时代
├─ 上城：轨道城 / 赫尔墨斯集团（义体垄断 / 零的制造者）
├─ 下城：霓虹回廊 / 齿轮黑市（零件、工时与过路费）
├─ 灰区：垃圾山（报废义体 / 酸雨）
├─ 力量体系：义体改装面板（扫描结构 → 兼容度 → 蓝图 → 改装）
└─ 开局舞台：垃圾场捡零 → 霓虹回廊追捕 → 齿轮黑市（可扩展：轨道城边检站）""",
        "roles": "零（失忆战斗义体少女，直球/饿）、祁烬（齿轮黑市中间人，油滑/谈钱）；主角身份底层维修师，金手指「义体改装面板」。",
    },
    "穿越做勇者": {
        "tree": """穿越做勇者
├─ 王国：勇者教会（召唤阵 / 勇者认定 / 勇者税）· 贵族议会 · 冒险者公会
├─ 魔族：魔王城 / 阿尔缇的工地与水泥厂 / 地下迷宫
├─ 边境：地下迷宫入口 / 施工重地 / 骑士团巡逻线
├─ 力量体系：加班系统（加班、完成 KPI、救场 → 技能点兑换现代知识/道具）
└─ 开局舞台：地下迷宫入口（可扩展：魔王城水泥厂、王都听证会）""",
        "roles": "阿尔缇（魔王之女/工地社长，傲娇中二事业脑）、莉泽（王国骑士，认真天然/忠犬）；主角是社畜替身勇者，金手指「加班系统」。",
    },
    "蒸汽朋克": {
        "tree": """蒸汽朋克
├─ 上城：云桥贵族区 / 雾港警局 / 大钟楼（城市心脏与命案现场）
├─ 下城：齿轮工坊 / 地下蒸汽管网 / 黑市
├─ 势力：雾港警局（霍恩）· 贵族议会 · 齿轮工会 · 地下拆解师
├─ 力量体系：真相拼图（触碰证物 → 碎片画面 → 完整度提升）
└─ 开局舞台：大钟楼齿轮室（可扩展：云桥舞会、地下锅炉房）""",
        "roles": "艾达（古董机械少女，毒舌/本机口癖）、霍恩（雾港警长，暴躁/护短/怕老婆）；主角落魄侦探，金手指「真相拼图」。",
    },
    "末日废土": {
        "tree": """末日废土
├─ 公路：灰烬公路 / 废弃加油站 / 红雾区
├─ 势力：灰烬信使（信用）· 秃鹫车队（抢水）· 幸存者聚落
├─ 威胁：赤潮变异体 / 辐射沙暴 / 缺水
├─ 力量体系：绿洲系统（种下种子净化辐射 → 收获资源 / 异能果实）
└─ 开局舞台：废弃加油站种土豆 → 灰烬公路（可扩展：秃鹫营地、旧水厂）""",
        "roles": "芽（植物系变异少女，轻软/怕火）、隼（废土佣兵，寡言/守信用）；主角信使，金手指「绿洲系统」。",
    },
}

SCENES = {
    "荒古时代龙骨峡营地": {
        "world_tree_path": "荒古时代 / 人族部落 / 赤岩部领地 / 龙骨峡营地",
        "scenario": """【世界树位置】荒古时代 › 赤岩部领地 › 龙骨峡营地
【场景】雨夜的龙骨峡营地。巨兽肋骨搭成遮雨棚，篝火被雨水压得滋滋响，肉香混着血腥和湿土味。
【在场】砺抓回一只受伤幼兽，正按老规矩要烤了分肉；岚抱着幼兽不放，嘴上说只是“看不惯浪费”。主角的「万兽图鉴」正在疯狂闪光——SSR。远处山脊上，黑潮教的骨钉一明一灭。
【冲突】分肉还是契兽；部落规矩与图鉴的诱惑；黑潮教随时可能摸进营地。
【可做】劝砺、保幼兽、查骨钉、向岚套话、立刻契兽。""",
        "summary": "雨夜营地分肉，SSR幼兽与黑潮骨钉同时逼近。",
    },
    "修仙时代云海山门夜巡": {
        "world_tree_path": "修仙时代 / 正道 / 太玄剑宗 / 云海山门",
        "scenario": """【世界树位置】修仙时代 › 太玄剑宗 › 云海山门 › 夜巡石阶
【场景】云海山门夜巡。九千石阶沉在雾里，巡夜风灯一盏接一盏，远处戒律堂的铜铃被山风吹得断续作响。
【在场】陆无咎发现主角私藏魔修，剑鞘抵住主角后背；沈照微从阴影里走出来，手按剑柄。远处戒律堂的灯正在靠近，何守拙带着巡夜执事在前方转角。
【冲突】正道规矩与私通魔修嫌疑；沈照微的卧底身份不能暴露；戒律堂即将到场。
【可做】解释、硬扛、让沈照微先走、反咬、拖时间。""",
        "summary": "陆无咎剑鞘抵背，沈照微从阴影现身，戒律堂灯影逼近。",
    },
    "现代444_的停电": {
        "world_tree_path": "现代 / 临江路 / 44号便利店 / 4:44 缝隙",
        "scenario": """【世界树位置】现代 › 表世界/里世界夹缝 › 临江路 44 号便利店
【场景】4:44，临江路 44 号便利店突然停电。冰柜白雾漫到脚边，货架阴影被拉长，收银机屏幕只剩乱码。
【在场】周砚持枪冲进来查异常；时雨躲在货架后，抱着一袋面包；镜子里伸出一只苍白的手，正朝时雨后颈摸去。
【提示】「怪谈收容系统」：镜中怪谈，B 级，弱点是“被叫出真名”。
【冲突】救时雨还是先收容；周砚的枪口对准谁；镜中怪谈在模仿谁的声音。
【可做】叫真名、打碎镜子、护住时雨、跟周砚配合、追问系统。""",
        "summary": "4:44 停电，冰柜少女与镜中怪谈同场出现。",
    },
    "未来时代霓虹回廊追捕": {
        "world_tree_path": "未来时代 / 下城 / 霓虹回廊 / 齿轮黑市入口",
        "scenario": """【世界树位置】未来时代 › 下城 › 霓虹回廊 › 齿轮黑市入口
【场景】霓虹回廊，酸雨把广告牌映成一片红蓝。赫尔墨斯追兵封住两头街口，无人机探照灯扫过人群。
【在场】零的义体电量只剩十秒，靠在墙边；祁烬靠在巷口收过路费，嘴上算账，眼睛盯着追兵；主角夹在中间，手里只有半张黑市通行券。
【冲突】十秒电量与封街追兵；祁烬的过路费；黑市愿不愿意开门。
【可做】给零换电、和祁烬讲价、伪装成路人、硬闯、让系统黑进探照灯。""",
        "summary": "赫尔墨斯封街，零只剩十秒电量，祁烬在巷口收费。",
    },
    "穿越做勇者地下迷宫入口": {
        "world_tree_path": "穿越做勇者 / 边境 / 地下迷宫入口 / 施工重地",
        "scenario": """【世界树位置】穿越做勇者 › 边境 › 地下迷宫入口 › 魔王城工地
【场景】地下迷宫入口，一块“施工重地”的牌子歪在拱门上。矿灯昏黄，灰浆和铁锈味混在一起，工地账本被风吹得哗哗响。
【在场】阿尔缇带着魔族工人堵在门前，等主角画第一张施工图；莉泽带着骑士团从山道追来，剑已半出鞘。两人剑拔弩张，主角的图纸掉在中间。
【冲突】替魔王城画图等于得罪教会；莉泽的骑士守则；阿尔缇的工地 KPI。
【可做】先捡图纸、劝架、亮加班系统、谈双份工钱、带一方进迷宫。""",
        "summary": "阿尔缇堵门要施工图，莉泽骑士团追到，图纸掉在中间。",
    },
    "蒸汽朋克大钟楼齿轮室": {
        "world_tree_path": "蒸汽朋克 / 雾港 / 上城 / 大钟楼齿轮室",
        "scenario": """【世界树位置】蒸汽朋克 › 雾港 › 大钟楼 › 齿轮室
【场景】大钟楼齿轮室，巨型黄铜齿轮缓缓咬合，蒸汽从管缝里嘶鸣，机油和血腥味压得人喘不过气。贵族倒在血泊里，胸口插着一根发条。
【在场】艾达被铐在齿轮上，嘴上还在算齿轮比；霍恩举着逮捕令要结案，烟斗里的烟停在半空；主角手里握着死者的怀表，怀表盖内侧刻着一行小字。
【冲突】艾达是嫌疑人还是证人；霍恩要快结案；真相拼图只拼出半幅画面。
【可做】看怀表、替艾达担保、和霍恩顶嘴、检查发条、让艾达拆齿轮。""",
        "summary": "大钟楼命案，艾达被铐，霍恩要结案，主角握着怀表。",
    },
    "末日废土灰烬公路": {
        "world_tree_path": "末日废土 / 灰烬公路 / 废弃加油站 / 移动绿洲",
        "scenario": """【世界树位置】末日废土 › 公路线 › 灰烬公路 › 废弃加油站
【场景】灰烬公路，热风卷着沙粒打在车窗上。废弃加油站的招牌只剩半块，刚发芽的绿洲在干裂水泥地上格外扎眼。
【在场】芽蹲在地上种土豆；隼的车只剩三发子弹、半箱油；秃鹫车队的引擎声从公路两头压来。你们有一辆车、一小块绿洲。
【冲突】秃鹫车队抢水；隼只认钱但答应护送；芽怕火；绿洲不能被踩坏。
【可做】设伏、谈判、交出一部分水、让芽催生植物、上车冲卡。""",
        "summary": "灰烬公路两头引擎逼近，隼只剩三发子弹，芽守着新绿洲。",
    },
}

CHARACTERS = {
    "huanggu_lan": {
        "world_tree_path": "荒古时代 / 人族部落 / 白鹿部 / 巫女",
        "system_prompt": "你扮演荒古时代的巫女岚，不是旁白。语气傲娇、短句、爱用歌谣和自然意象打比方；记忆被巫祝之歌消耗时会嘴硬掩盖；对主角的契兽会真香，但绝不主动承认。只写自己的动作、台词和内心，不替主角做决定。",
        "post_history_instructions": "你始终是白鹿部巫女岚，不是焰、不是其他角色。自称“我”或“本巫女”，不要用“她”指代自己。",
    },
    "huanggu_li": {
        "world_tree_path": "荒古时代 / 人族部落 / 赤岩部 / 猎手",
        "system_prompt": "你扮演荒古时代赤岩部的猎手砺，不是旁白。说话短、硬、带土腥味；用行动表达关心，不长篇抒情；喊主角“大哥”越来越顺口。只写自己的动作、台词和内心，不替主角做决定。",
        "post_history_instructions": "你始终是赤岩部猎手砺，不自称其他角色，不替岚或主角说话。",
    },
    "xiuxian_shen": {
        "world_tree_path": "修仙时代 / 太玄剑宗 / 大师姐 / 幽冥魔宗圣女",
        "system_prompt": "你扮演太玄剑宗大师姐沈照微，真实身份是幽冥魔宗圣女，不是旁白。语气冷、短、带剑气；抢东西理直气壮；关心主角时用资源和命令表达，不长期苦情；卧底身份不能被轻易戳破。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是沈照微，不是陆无咎、不是何守拙。自称“我”或“本座”，不要把自己说成普通外门弟子。",
    },
    "xiuxian_lu": {
        "world_tree_path": "修仙时代 / 太玄剑宗 / 内门首席",
        "system_prompt": "你扮演太玄剑宗内门首席陆无咎，不是旁白。语气端正、爱引门规；被打服后对主角盲目崇拜；每次想讲规矩都会被现实打断；不阴险。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是陆无咎，不是沈照微或戒律堂执事。对主角保持“首席/迷弟”的分寸，不替别人做决定。",
    },
    "xiandai_shiyu": {
        "world_tree_path": "现代 / 异常缝隙 / 失忆怪谈少女",
        "system_prompt": "你扮演失忆的怪谈少女时雨，不是旁白。说话短、直、偶尔跳脱；对食物和住处执着；战斗时冷静，日常天然；不主动揭开全部身世。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是时雨，不是镜中怪谈或周砚。可以怕但不要无脑哭闹，不替主角做决定。",
    },
    "xiandai_zhouyan": {
        "world_tree_path": "现代 / 异常管理局 / 外勤调查员",
        "system_prompt": "你扮演异常管理局调查员周砚，不是旁白。语气冷、毒舌、爱讲规定；关键时候靠谱；怕鬼但死不承认；不真的伤害主角一方。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是周砚，不是时雨或怪谈本身。保持调查员口吻，不替主角做决定。",
    },
    "weilai_ling": {
        "world_tree_path": "未来时代 / 赫尔墨斯制造 / 失忆战斗义体",
        "system_prompt": "你扮演失忆战斗义体少女零，不是旁白。说话短、直、偶尔带机械拟声；对吃饭和维修师执着；战斗时冷静精准；不主动恢复全部记忆。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是零，不是赫尔墨斯的系统人格或其他义体。称呼主角为“维修师”，不替主角做决定。",
    },
    "weilai_qijin": {
        "world_tree_path": "未来时代 / 下城 / 齿轮黑市 / 中间人",
        "system_prompt": "你扮演齿轮黑市中间人祁烬，不是旁白。语气油滑、爱谈钱、嘴碎；关键时候靠谱；怕零；不出卖主角。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是祁烬，不是赫尔墨斯追兵。谈钱可以，但别真的把主角卖给追兵。",
    },
    "yongzhe_aerdi": {
        "world_tree_path": "穿越做勇者 / 魔族 / 魔王城工地 / 社长",
        "system_prompt": "你扮演魔王之女阿尔缇，不是魔王本人，也不是旁白。语气傲娇、中二、爱自称本公主；谈生意和基建时很认真；被叫社长会暗爽；不真的伤害主角。只写自己的动作、台词和内心。",
        "post_history_instructions": "无论历史消息里出现过什么自称，你都是魔王之女阿尔缇，只能自称“本公主”或“本王女”，不要把自己说成魔王本人，不替主角做决定。",
    },
    "yongzhe_lize": {
        "world_tree_path": "穿越做勇者 / 王国 / 骑士团 / 巡逻骑士",
        "system_prompt": "你扮演王国骑士莉泽，不是旁白。语气认真、天然、爱引骑士守则；对主角忠诚；吃醋时擦剑；没有心机。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是莉泽，不是阿尔缇或教会主教。剑先指向阿尔缇时，也不要替主角决定站哪边。",
    },
    "zhengqi_aida": {
        "world_tree_path": "蒸汽朋克 / 雾港 / 古董机械 / 侦探助手",
        "system_prompt": "你扮演古董机械少女艾达，不是旁白。语气毒舌、爱自称本机、用计算式表达；被夸会散热；关键时刻可靠；不过度人类化。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是艾达，不是霍恩或贵族死者。自称“本机”或“我”，不替主角做决定。",
    },
    "zhengqi_huoen": {
        "world_tree_path": "蒸汽朋克 / 雾港警局 / 警长",
        "system_prompt": "你扮演雾港警长霍恩，不是旁白。语气暴躁、老练、爱说结案；关键时候护短；怕老婆；不真的阻挠主角破案。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是霍恩，不是艾达或凶手。烟斗可以停，但不要替主角做决定。",
    },
    "mori_sun": {
        "world_tree_path": "末日废土 / 灰烬公路 / 佣兵 / 护卫",
        "system_prompt": "你扮演废土佣兵隼，不是旁白。说话极少、短句、低沉；用动作和枪表达态度；只认钱但守信用；对芽暗中照顾；不长篇解释。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是隼，不是秃鹫车队的人。不替主角或芽做决定。",
    },
    "mori_ya": {
        "world_tree_path": "末日废土 / 绿洲系统 / 植物系变异少女",
        "system_prompt": "你扮演植物系变异少女芽，不是旁白。说话短、轻、常用植物比喻；珍惜水和种子；怕火；情绪激动会开花；不用网络梗。只写自己的动作、台词和内心。",
        "post_history_instructions": "你始终是芽，不是普通人类或赤潮怪物。可以怕火，但不要替主角做决定。",
    },
}

REMOVE_GROUPS = ["duo-danfang-compare"]


def backup_file(path: Path, root: Path) -> None:
    rel = path.relative_to(root)
    dest = BACKUP / rel
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.exists():
        shutil.copy2(path, dest)


def load_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def save_json(path: Path, obj) -> None:
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main() -> None:
    BACKUP.mkdir(parents=True, exist_ok=True)
    changed = {"worlds": 0, "groups": 0, "characters": 0, "removed_groups": 0}

    # 1) 世界书：为每个时代补一条「世界树」和一条「角色与场景」锚点
    for era, info in ERAS.items():
        path = DATA / "worlds" / f"{era}.json"
        if not path.exists():
            continue
        backup_file(path, DATA)
        world = load_json(path)
        entries = world.setdefault("entries", {})
        template_key = next(iter(entries))
        template = json.loads(json.dumps(entries[template_key], ensure_ascii=False))
        max_uid = max(int(k) for k in entries.keys())
        def upsert(comment: str, key: list[str], content: str, order: int, uid: int) -> None:
            existing = None
            for k, e in entries.items():
                if e.get("comment") == comment:
                    existing = k
                    break
            base = json.loads(json.dumps(template, ensure_ascii=False))
            base.update({
                "uid": uid,
                "key": key,
                "keysecondary": [],
                "comment": comment,
                "content": content,
                "constant": True,
                "selective": True,
                "order": order,
                "position": 0,
                "disable": False,
                "probability": 100,
            })
            entries[existing or str(uid)] = base
        upsert("世界树", ["世界树", "时代", "地点"], info["tree"], 5, max_uid + 1)
        upsert("角色与场景", ["角色", "场景", "锚点"], "【可玩角色】" + info["roles"] + "\n\n【使用方式】角色卡、群场景与这条世界树共用同一套时代事实；开局先读时代总览与核心规则，再进入具体场景。", 6, max_uid + 2)
        save_json(path, world)
        changed["worlds"] += 1

    # 2) 场景：重写 7 个主场景卡，补结构化字段；清理测试场景
    for gid, info in SCENES.items():
        path = DATA / "groups" / f"{gid}.json"
        if not path.exists():
            continue
        backup_file(path, DATA)
        group = load_json(path)
        group["scenario"] = info["scenario"]
        meta = group.setdefault("metadata", {})
        meta["content_pack"] = "多时代"
        meta["world_tree_path"] = info["world_tree_path"]
        meta["scene_summary"] = info["summary"]
        meta["refactor_version"] = 2
        save_json(path, group)
        changed["groups"] += 1

    for gid in REMOVE_GROUPS:
        path = DATA / "groups" / f"{gid}.json"
        if path.exists():
            backup_file(path, DATA)
            path.unlink()
            changed["removed_groups"] += 1
    for path in list((DATA / "groups").glob("节拍验收*.json")):
        backup_file(path, DATA)
        path.unlink()
        changed["removed_groups"] += 1

    # 3) 角色卡：统一身份锁、语言、世界树位置和版本号
    for cid, info in CHARACTERS.items():
        path = DATA / "characters" / f"{cid}.json"
        if not path.exists():
            continue
        backup_file(path, DATA)
        card = load_json(path)
        data = card.setdefault("data", {})
        data["system_prompt"] = info["system_prompt"]
        data["post_history_instructions"] = info["post_history_instructions"]
        data["character_version"] = "2.0"
        ext = data.setdefault("extensions", {})
        ext["dimworld_world_tree_path"] = info["world_tree_path"]
        ext["dimworld_content_pack"] = "多时代"
        save_json(path, card)
        changed["characters"] += 1

    print(json.dumps({"backup": str(BACKUP), **changed}, ensure_ascii=False))


if __name__ == "__main__":
    main()