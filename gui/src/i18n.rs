//! 多语言：以中文原文为 key 的轻量字典（覆盖界面外壳；场景/网名等数据不翻译）。

use crate::app::settings::Lang;

static EN: &[(&str, &str)] = &[
    // 菜单栏 / 通用
    ("文件", "File"), ("编辑", "Edit"), ("视图", "View"), ("帮助", "Help"),
    ("已保存", "Saved"), ("没有可撤销的操作", "Nothing to undo"), ("已撤销", "Undone"),
    ("没有可重做的操作", "Nothing to redo"), ("已重做", "Redone"), ("适合窗口", "Fit to window"),
    ("不能把引脚连到自己", "Cannot connect a pin to itself"), ("已经是顶层图纸", "Already at the top sheet"), ("未保存", "Unsaved"), ("适合", "Fit"),
    ("撤销", "Undo"), ("重做", "Redo"), ("旋转", "Rotate"), ("删除", "Delete"),
    ("保存", "Save"), ("退出", "Quit"), ("导出网表", "Export netlist"), ("适合窗口", "Fit to window"),
    ("导出 SVG", "Export SVG"), ("导出 PDF", "Export PDF"),
    ("选择", "Select"), ("放置", "Place"), ("连线", "Wire"), ("平移", "Pan"),
    // 左侧
    ("器件库", "Library"), ("搜索器件…", "Search components..."), ("器件", "Components"),
    // 属性
    ("属性", "Properties"), ("未选中元件", "No selection"), ("元件", "Element"),
    ("原理图编辑器", "Schematic Editor"), ("参数", "Parameters"), ("无问题", "No issues"),
    ("宽度", "Width"), ("高度", "Height"), ("子图", "Subsheets"), ("标签", "Labels"), ("总线", "Buses"), ("已选中", "Selected"),
    ("条连线", "nets"), ("未保存", "Unsaved"), ("未选中", "Nothing"), ("事件:", "event:"),
    ("右键网络 → 添加探针，波形显示在这里", "Right-click a net → add probe; waveform shows here"),
    ("网", "Nets"), ("格式", "Format"), ("场景", "Sheet"), ("引脚 / 网", "Pins / Nets"),
    ("电气量（求解快照）", "Electrical values (snapshot)"), ("电压", "Voltage"),
    ("电流", "Current"), ("亮度", "Brightness"),
    // 时间轴
    ("播放", "Play"), ("暂停", "Pause"), ("上一步", "Prev"), ("下一步", "Next"),
    ("样本", "Sample"), ("事件驱动", "event-driven"), ("窗口", "window"),
    // 状态栏
    ("缩放", "Zoom"), ("网格", "Grid"), ("选中", "Selected"), ("无快照", "no snapshot"),
    ("组件包", "Packages"), ("场景已加载", "scene loaded"), ("个连线", "nets"),
    ("外置 trace", "external trace"), ("无 circuit-trace", "no circuit-trace"),
    // 视图菜单
    ("主题", "Theme"), ("设置", "Settings"), ("设置…", "Settings…"),
    ("设置自动保存到用户配置目录", "Settings are saved to your user config directory"), ("深色（Zed）", "Dark (Zed)"), ("浅色", "Light"),
    ("高对比", "High contrast"), ("深色", "Dark"), ("波形面板 ✓", "Waveforms ✓"), ("波形面板", "Waveforms"),
    ("空格 + 拖", "Space + drag"), ("中键拖", "Middle-drag"), ("滚轮", "Wheel"), ("方向键", "Arrow keys"), ("语言", "Language"), ("字号", "Text size"),
    ("小", "Small"), ("标准", "Default"), ("大", "Large"), ("无障碍", "Accessibility"),
    // 语言名：中文模式下自称"中文"，英文模式下译作 Chinese（二者共用一条词条）
    ("中文", "Chinese"),
    // 帮助/右键
    ("快捷键", "Shortcuts"), ("快捷键帮助", "Keyboard shortcuts"),
    ("重命名连线", "Rename net"), ("自动布线（A*）", "Auto-route (A*)"), ("复制", "Duplicate"), ("全选", "Select all"),
    ("删除元件", "Delete element"), ("删除连线", "Delete wire"), ("删除此段连线", "Delete segment"), ("删除整条连线", "Delete entire net"), ("取消", "Cancel"),
    ("确定", "OK"), ("重命名", "Rename"), ("当前", "current"),
    // 快捷键面板分组/动作
    ("工具", "Tools"), ("视图", "View"), ("编辑", "Edit"),
    ("选择工具", "Select tool"), ("放置工具（点画布放器件）", "Place tool (click canvas)"),
    ("连线工具（点/拖引脚）", "Wire tool (click/drag pins)"), ("临时平移", "Temporary pan"),
    ("平移画布", "Pan canvas"), ("以光标为中心缩放", "Zoom at cursor"), ("放大", "Zoom in"),
    ("缩小", "Zoom out"), ("缩放 100%", "Zoom 100%"), ("保存场景", "Save scene"),
    ("导出网表 znet/1", "Export znet/1"), ("复制选中元件", "Duplicate selection"),
    ("删除选中元件/连线", "Delete selection/net"), ("旋转 90°", "Rotate 90°"),
    ("微调 1 格（Shift ×5）", "Nudge 1 grid (Shift ×5)"), ("取消选择/取消连线", "Cancel selection/wire"),
    ("显示/隐藏快捷键帮助", "Toggle shortcut help"), ("显示网格 ✓", "Show grid ✓"),
    ("显示网格", "Show grid"), ("隐藏网格", "Hide grid"), ("重命名连线", "Rename net"),
    // 其它
    ("重命名连线 · 当前", "Rename net · current"),
    ("回车确认 · Esc 取消 · 重名会被拒绝", "Enter to confirm · Esc to cancel · duplicate names rejected"),
    ("事件: —", "event: —"), ("事件:", "event:"), ("项", "items"),
    ("电源", "Power"), ("地", "GND"), ("信号", "Signal"),
    ("无快照", "no snapshot"), ("未保存", "Unsaved"), ("已保存", "Saved"),
    ("主题已切换", "Theme changed"), ("语言已切换", "Language changed"),
    ("重命名连线", "Rename net"), ("自动布线（A*）", "Auto-route (A*)"), ("全选", "Select all"),
    ("P1：多选/框选/撤销/搜索/菜单已接", "P1: multi-select / rubber band / undo / search / menus wired"),
    ("关于 zhul-simulation", "About zhul-simulation"),
    ("无障碍", "Accessibility"), ("已选中", "selected"), ("条连线", "nets"),
    ("点 + 放置 · 拖拽元件 · 滚轮缩放", "Click + to place · drag parts · wheel to zoom"), ("标准", "Default"), ("大", "Large"), ("小", "Small"),
    ("Esc / 点击关闭", "Esc / click to close"), ("Enter 跳转 · Esc 关闭", "Enter to jump · Esc to close"),
    ("无 circuit-trace（zs test --circuit-trace）", "No circuit-trace (zs test --circuit-trace)"),
    // 状态栏 / 菜单里同名的静态短语（input.rs 布线模式、拖放取消等）
    ("已取消拖动", "Drag canceled"), ("已取消拖放", "Drop canceled"),
    ("布线模式：正交", "Routing: orthogonal"), ("布线模式：正交 ✓", "✓ Routing: orthogonal"),
    ("布线模式：45°", "Routing: 45°"), ("布线模式：45° ✓", "✓ Routing: 45°"),
    // 菜单栏 / macOS 系统菜单
    ("左对齐", "Align left"), ("水平居中", "Align center horizontally"), ("右对齐", "Align right"),
    ("顶对齐", "Align top"), ("垂直居中", "Align center vertically"), ("底对齐", "Align bottom"),
    ("水平等距", "Distribute horizontally"), ("垂直等距", "Distribute vertically"),
    ("水平镜像", "Mirror horizontally"), ("重新加载场景", "Reload scene"),
    ("导出波形 HTML", "Export waveform HTML"), ("返回上级图纸", "Go to parent sheet"),
    ("恢复自动保存", "Restore autosave"), ("服务", "Services"),
    ("退出 zhul-simulation", "Quit zhul-simulation"),
    ("zhul-simulation · GPUI 原理图编辑器 · ZSCH/1", "zhul-simulation · GPUI Schematic Editor · ZSCH/1"),
    // 右键菜单 / 面板
    ("移除探针", "Remove probe"), ("添加仿真探针", "Add simulation probe"),
    ("放置网络标签（本地）", "Place net label (local)"), ("放置网络标签（全局）", "Place net label (global)"),
    ("切换远程标签接线", "Toggle remote label wiring"),
    ("模块化远程标签接线", "Modular remote labels"),
    ("切换全部实体走线", "Switch all to physical wires"),
    ("已切换为模块化远程标签接线", "Switched to modular remote label wiring"),
    ("已切换为全部实体走线", "Switched all nets to physical wires"),
    ("远程标记网", "Remote nets"),
    ("网络属性", "Net properties"),
    ("按 E 或点击下方输入框无痕重命名", "Press E or click below to rename inline"),
    ("网络名称", "Net name"),
    ("切换为实体走线", "Switch to physical wire"),
    ("切换为远程标签接线", "Switch to remote label"),
    ("连接引脚", "Connected pins"),
    ("选中网络", "Selected net"),
    ("Wi-Fi / 网络调用", "Wi-Fi / HTTP Call"),
    ("GET 状态", "GET Status"),
    ("POST 呼叫", "POST Ring"),
    ("POST 开锁", "POST Unlock"),
    ("4×4 矩阵键盘交互", "4×4 Matrix Keypad"),
    ("最近按键", "Last key"),
    ("输入缓冲", "Input buffer"),
    ("清空输入", "Clear buffer"),
    ("RC522 IC/NFC 卡片测试", "RC522 IC/NFC Card Test"),
    ("从文件加载卡片测试数据…", "Load card test file…"),
    ("靠近刷卡", "Tap card"),
    ("蜂鸣器系统发声", "Buzzer System Audio"),
    ("系统声音：已开启", "System audio: ON"),
    ("系统声音：已静音", "System audio: Muted"),
    ("立即鸣响测试 (2.7kHz)", "Test Beep (2.7kHz)"),
    ("蜂鸣器已通过系统音频鸣响", "Buzzer beeped via system audio"),
    ("系统麦克风采集", "System Microphone"),
    ("停止系统麦克风", "Stop System Mic"),
    ("开启系统麦克风采集", "Start System Mic"),
    ("白名单门禁卡", "Authorized Door Card"),
    ("访客临时卡", "Guest Temp Card"),
    ("未授权测试卡", "Unauthorized Test Card"),
    ("IC/NFC 卡", "IC/NFC Card"),
    ("文件里未解析到任何有效卡片 UID", "No valid card UID found in file"),
    ("麦克风采集已停止", "Microphone capture stopped"),
    ("正在启动系统麦克风…", "Starting system microphone…"),
    ("系统摄像头采集", "System Camera"),
    ("停止系统摄像头", "Stop System Camera"),
    ("开启系统摄像头采集", "Start System Camera"),
    ("摄像头采集已停止", "Camera capture stopped"),
    ("正在启动系统摄像头…", "Starting system camera…"),
    ("系统摄像头真彩实时推流中", "System camera streaming (true color)"),
    ("微控制器 MCU", "MCUs"),
    ("基础无源器件", "Passives"),
    ("分立半导体", "Semiconductors"),
    ("电源管理", "Power & Regulators"),
    ("显示与视觉", "Displays & Vision"),
    ("传感器", "Sensors"),
    ("通信与无线", "Comms & Wireless"),
    ("逻辑与接口", "Logic & Interface"),
    ("音频外设", "Audio"),
    ("交互与指示", "Input & Indicators"),
    ("接插件", "Connectors"),
    ("协议仿真与仪器", "Simulators & Instruments"),
    ("收起", "Collapse"),
    ("简体中文", "Simplified Chinese"),
    ("繁體中文", "Traditional Chinese"),
    ("日本語", "Japanese"),
    ("实时交互与状态", "Live Controls & State"),
    ("输出引脚", "Output Pins"),
    ("协议仿真终端", "Protocol Simulator Console"),
    ("发送测试帧 1", "Send Frame 1"),
    ("发送测试帧 2", "Send Frame 2"),
    ("清空日志", "Clear Log"),
    ("暂无收发帧记录", "No frames yet"),
    ("双击", "double-click"), ("放置总线", "Place bus"), ("删除总线", "Delete bus"),
    ("原理图画布", "Schematic canvas"), ("查找位号 / 网名", "Find refdes / net"), ("探针", "Probe"),
    ("时间轴", "Timeline"), ("滚轮缩放 · Shift+滚轮平移", "Wheel to zoom · Shift+wheel to pan"),
    ("波形", "Waves"), ("专注", "Zen"), ("专注模式", "Zen Mode"), ("固件与仿真", "Firmware & Simulation"),
    ("文本", "Text"), ("文本标注", "Text Note"), ("文本元素", "Text Element"), ("文本内容", "Content"),
    ("样式", "Style"), ("加粗", "Bold"), ("边框", "Box"), ("颜色", "Color"),
    ("导出", "Export"), ("导出 KiCad", "Export KiCad"), ("导出立创EDA", "Export EasyEDA"),
    ("导出 SPICE", "Export SPICE"), ("导出 BOM", "Export BOM"),
    (".pdf · 矢量打印原理图", ".pdf · Printable vector schematic"),
    (".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9"),
    (".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA"),
    (".svg · 矢量图形", ".svg · Vector graphic"),
    (".cir · LTspice / ngspice", ".cir · LTspice / ngspice"),
    (".bom.csv · 物料清单", ".bom.csv · Bill of Materials"),
    (".znet.json · zhul 仿真网表", ".znet.json · zhul simulation netlist"),
    (".waves.html · ECharts", ".waves.html · ECharts"),
    ("器件库 ✓", "Library ✓"), ("属性栏", "Inspector"), ("属性栏 ✓", "Inspector ✓"),
    ("时间轴 ✓", "Timeline ✓"), ("重置窗口布局", "Reset Layout"), ("已重置窗口布局", "Window layout reset"),
    // 事件日志 / 命中提示
    ("场景已修改", "Scene modified"), ("已导出", "Exported"), ("右键菜单", "Context menu"),
    ("悬空", "unconnected"),
    ("交叉选择（右→左）", "Crossing selection (right→left)"), ("窗选（左→右）", "Window selection (left→right)"),
    ("还没有探针：右键网络 → 添加仿真探针", "No probes yet: right-click a net → add a simulation probe"),
    // MCU 型号与固件上传/运行
    ("芯片型号与固件", "MCU Model & Firmware"),
    ("固件", "Firmware"),
    ("未加载固件", "No firmware loaded"),
    ("上传 .hex/.bin", "Upload .hex/.bin"),
    ("运行仿真", "Run Sim"),
    ("仿真中…", "Simulating…"),
    ("停止", "Stop"),
    ("仿真时长", "Duration"),
    ("仿真步长", "Step (dt)"),
    ("步长", "dt"),
    ("示例", "Examples"),
    ("项目", "Projects"),
    ("打开项目…", "Open Project…"),
    ("最近项目", "Recent Projects"),
    ("内置示例", "Built-in Examples"),
    ("WiFi 门铃 · 门口终端 DOOR-01", "WiFi Doorbell · Outdoor DOOR-01"),
    ("WiFi 门铃 · 室内终端 IN-01", "WiFi Doorbell · Indoor IN-01"),
    ("ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 锁", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V Lock"),
    ("ESP32-S3 · ILI9341 2.8\" · I²S · 3键 · 蜂鸣器", "ESP32-S3 · ILI9341 2.8\" · I²S · 3-Key · Buzzer"),
    ("STM32 流水灯", "STM32 LED Chaser"),
    ("STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED"),
    ("ESP32-S3 GPIO45 闪烁", "ESP32-S3 GPIO45 Blink"),
    ("AVR ADC 采样", "AVR ADC Sampling"),
    ("8051 基础 LED", "8051 Basic LED"),
];

/// 主流多语言核心词典：(简体中文, 繁體中文, 日本語, 한국어, Deutsch, Français, Español)。
const MULTI: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
    // 菜单与工具栏
    ("文件", "檔案", "ファイル", "파일", "Datei", "Fichier", "Archivo"),
    ("编辑", "編輯", "編集", "편집", "Bearbeiten", "Édition", "Editar"),
    ("视图", "檢視", "表示", "보기", "Ansicht", "Affichage", "Ver"),
    ("帮助", "說明", "ヘルプ", "도움말", "Hilfe", "Aide", "Ayuda"),
    ("选择", "選取", "選択", "선택", "Auswahl", "Sélection", "Seleccionar"),
    ("放置", "放置", "配置", "배치", "Platzieren", "Placer", "Colocar"),
    ("连线", "連線", "配線", "배선", "Verdrahten", "Câbler", "Cablear"),
    ("平移", "平移", "移動", "이동", "Verschieben", "Déplacer", "Mover"),
    ("文本", "文字", "テキスト", "텍스트", "Text", "Texte", "Texto"),
    ("撤销", "復原", "元に戻す", "실행 취소", "Rückgängig", "Annuler", "Deshacer"),
    ("重做", "重做", "やり直し", "다시 실행", "Wiederholen", "Rétablir", "Rehacer"),
    ("旋转", "旋轉", "回転", "회전", "Drehen", "Pivoter", "Rotar"),
    ("删除", "刪除", "削除", "삭제", "Löschen", "Supprimer", "Eliminar"),
    ("保存", "儲存", "保存", "저장", "Speichern", "Enregistrer", "Guardar"),
    ("导出", "匯出", "エクスポート", "내보내기", "Exportieren", "Exporter", "Exportar"),
    ("项目", "專案", "プロジェクト", "프로젝트", "Projekt", "Projet", "Proyecto"),
    ("适合", "適合畫面", "全体表示", "화면 맞춤", "Einpassen", "Ajuster", "Ajustar"),
    ("器件库", "元件庫", "部品ライブラリ", "부품 라이브러리", "Bauteile", "Composants", "Componentes"),
    ("属性", "屬性", "プロパティ", "속성", "Eigenschaften", "Propriétés", "Propiedades"),
    ("属性栏", "屬性欄", "プロパティ", "속성 패널", "Eigenschaften", "Propriétés", "Propiedades"),
    ("波形", "波形", "波形", "파형", "Wellenform", "Formes d'onde", "Ondas"),
    ("波形面板", "波形面板", "波形パネル", "파형 패널", "Wellenform-Panel", "Panneau d'ondes", "Panel de ondas"),
    ("时间轴", "時間軸", "タイムライン", "타임라인", "Zeitleiste", "Chronologie", "Línea de tiempo"),
    ("专注", "專注", "集中", "집중", "Fokus", "Focus", "Enfoque"),
    ("专注模式", "專注模式", "集中モード", "집중 모드", "Fokusmodus", "Mode focus", "Modo enfoque"),
    ("搜索器件…", "搜尋元件…", "部品を検索…", "부품 검색…", "Bauteile suchen…", "Rechercher…", "Buscar piezas…"),
    ("收起", "收合", "折りたたむ", "접기", "Einklappen", "Réduire", "Contraer"),
    // 12 大器件库分类
    ("微控制器 MCU", "微控制器 MCU", "マイコン (MCU)", "마이크로컨트롤러 (MCU)", "Mikrocontroller (MCU)", "Microcontrôleurs (MCU)", "Microcontroladores (MCU)"),
    ("基础无源器件", "基礎被動元件", "受動部品", "수동 소자", "Passive Bauteile", "Composants passifs", "Componentes pasivos"),
    ("分立半导体", "分立半導體", "ディスクリート半導体", "개별 반도체", "Halbleiter", "Semi-conducteurs", "Semiconductores"),
    ("电源管理", "電源管理", "電源管理", "전원 관리", "Stromversorgung", "Alimentation", "Alimentación"),
    ("显示与视觉", "顯示與視覺", "ディスプレイ・映像", "디스플레이·비전", "Displays & Optik", "Affichage & Vision", "Pantallas y Visión"),
    ("传感器", "感測器", "センサー", "센서", "Sensoren", "Capteurs", "Sensores"),
    ("通信与无线", "通訊與無線", "通信・ワイヤレス", "통신·무선", "Kommunikation & Funk", "Communication & Sans fil", "Comunicación e Inalámbrico"),
    ("逻辑与接口", "邏輯與介面", "ロジック・I/F", "로직·인터페이스", "Logik & Schnittstellen", "Logique & Interfaces", "Lógica e Interfaz"),
    ("音频外设", "音訊周邊", "オーディオ", "오디오", "Audio", "Audio", "Audio"),
    ("交互与指示", "互動與指示", "入力・インジケータ", "입력·표시기", "Eingabe & Anzeige", "Entrée & Indicateurs", "Entrada e Indicadores"),
    ("接插件", "連接器", "コネクタ", "커넥터", "Steckverbinder", "Connecteurs", "Conectores"),
    ("协议仿真与仪器", "協定模擬與儀器", "プロトコル・計測器", "프로토콜 시뮬레이터", "Protokoll & Messgeräte", "Simulateurs & Instruments", "Simuladores e Instrumentos"),
    // 属性栏与仿真
    ("未选中元件", "未選取元件", "部品未選択", "선택된 부품 없음", "Kein Bauteil gewählt", "Aucun composant sélectionné", "Sin selección"),
    ("元件", "元件", "部品", "부품", "Bauteile", "Composants", "Componentes"),
    ("网", "網路", "ネット", "네트", "Netze", "Réseaux", "Redes"),
    ("格式", "格式", "形式", "형식", "Format", "Format", "Formato"),
    ("场景", "場景", "シート", "시트", "Blatt", "Feuille", "Hoja"),
    ("网格", "網格", "グリッド", "그리드", "Raster", "Grille", "Cuadrícula"),
    ("宽度", "寬度", "幅", "너비", "Breite", "Largeur", "Ancho"),
    ("高度", "高度", "高さ", "높이", "Höhe", "Hauteur", "Alto"),
    ("参数", "參數", "パラメータ", "파라미터", "Parameter", "Paramètres", "Parámetros"),
    ("引脚 / 网", "腳位 / 網路", "ピン / ネット", "핀 / 네트", "Pins / Netze", "Broches / Réseaux", "Pines / Redes"),
    ("无问题", "無問題", "問題なし", "문제 없음", "Keine Probleme", "Aucun problème", "Sin problemas"),
    ("运行仿真", "執行模擬", "シミュレーション実行", "시뮬레이션 실행", "Simulation starten", "Lancer simulation", "Ejecutar simulación"),
    ("停止", "停止", "停止", "중지", "Stopp", "Arrêter", "Detener"),
    ("播放", "播放", "再生", "재생", "Abspielen", "Lire", "Reproducir"),
    ("暂停", "暫停", "一時停止", "일시정지", "Pause", "Pause", "Pausa"),
    ("上一步", "上一步", "前へ", "이전", "Zurück", "Précédent", "Anterior"),
    ("下一步", "下一步", "次へ", "다음", "Weiter", "Suivant", "Siguiente"),
    ("电源", "電源", "電源", "전원", "Strom", "Alim.", "Alim."),
    ("地", "地", "GND", "접지", "Masse", "Masse", "Tierra"),
    ("信号", "訊號", "信号", "신호", "Signal", "Signal", "Señal"),
    ("设置", "設定", "設定", "설정", "Einstellungen", "Paramètres", "Ajustes"),
    ("设置…", "設定…", "設定…", "설정…", "Einstellungen…", "Paramètres…", "Ajustes…"),
    ("主题", "主題", "テーマ", "테마", "Design", "Thème", "Tema"),
    ("深色", "深色", "ダーク", "다크", "Dunkel", "Sombre", "Oscuro"),
    ("浅色", "淺色", "ライト", "라이트", "Hell", "Clair", "Claro"),
    ("高对比", "高對比", "ハイコントラスト", "고대비", "Hoher Kontrast", "Contraste élevé", "Alto contraste"),
    ("语言", "語言", "言語", "언어", "Sprache", "Langue", "Idioma"),
    ("字号", "字級", "文字サイズ", "글꼴 크기", "Schriftgröße", "Taille police", "Tamaño fuente"),
    ("小", "小", "小", "작게", "Klein", "Petit", "Pequeño"),
    ("标准", "標準", "標準", "보통", "Normal", "Normal", "Normal"),
    ("大", "大", "大", "크게", "Groß", "Grand", "Grande"),
    ("实时交互与状态", "即時互動與狀態", "ライブ操作・状態", "실시간 제어 및 상태", "Live-Steuerung & Status", "Contrôles & État", "Controles y Estado"),
    ("输出引脚", "輸出腳位", "出力ピン", "출력 핀", "Ausgangspins", "Broches de sortie", "Pines de salida"),
    ("协议仿真终端", "協定模擬終端", "プロトコル端末", "프로토콜 터미널", "Protokoll-Konsole", "Console protocole", "Consola de protocolo"),
    ("固件与仿真", "韌體與模擬", "ファームウェア・模擬", "펌웨어 및 시뮬레이션", "Firmware & Simulation", "Firmware & Simulation", "Firmware y Simulación"),
    ("仿真时长", "模擬時長", "模擬時間", "시뮬레이션 시간", "Simulationsdauer", "Durée simulation", "Duración sim."),
    ("仿真步长", "模擬步長", "ステップ幅", "스텝 간격", "Schrittweite", "Pas de temps", "Paso de sim."),
    ("固件", "韌體", "ファームウェア", "펌웨어", "Firmware", "Firmware", "Firmware"),
    ("重置窗口布局", "重設視窗配置", "レイアウトをリセット", "레이아웃 초기화", "Layout zurücksetzen", "Réinitialiser disposition", "Restablecer diseño"),
    ("设置自动保存到用户配置目录", "設定自動儲存至使用者設定目錄", "設定は自動的に保存されます", "설정은 자동으로 저장됩니다", "Einstellungen werden automatisch gespeichert", "Enregistré automatiquement", "Guardado automáticamente"),
];

pub fn t(lang: Lang, zh: &str) -> String {
    if lang == Lang::Zh {
        return zh.to_string();
    }
    if lang != Lang::En {
        if let Some(row) = MULTI.iter().find(|r| r.0 == zh) {
            let s = match lang {
                Lang::ZhTw => row.1,
                Lang::Ja => row.2,
                Lang::Ko => row.3,
                Lang::De => row.4,
                Lang::Fr => row.5,
                Lang::Es => row.6,
                _ => row.0,
            };
            return s.to_string();
        }
        if lang == Lang::ZhTw {
            return zh.to_string();
        }
    }
    EN.iter().find(|(k, _)| *k == zh).map(|(_, v)| v.to_string()).unwrap_or_else(|| zh.to_string())
}

/// 引脚逻辑电平本地化（求解快照中的 `"high"` / `"low"` / `"unknown"`）。
pub fn level_label(lang: Lang, level: &str) -> String {
    match (lang, level) {
        (Lang::Zh | Lang::ZhTw, "high") => "高".into(),
        (Lang::Zh | Lang::ZhTw, "low") => "低".into(),
        (Lang::Zh, "unknown") => "不确定".into(),
        (Lang::ZhTw, "unknown") => "不確定".into(),
        (Lang::Ja, "high") => "H".into(),
        (Lang::Ja, "low") => "L".into(),
        (Lang::Ja, "unknown") => "不定".into(),
        (Lang::Ko, "high") => "높음".into(),
        (Lang::Ko, "low") => "낮음".into(),
        (Lang::Ko, "unknown") => "미정".into(),
        (Lang::De, "high") => "HOCH".into(),
        (Lang::De, "low") => "TIEF".into(),
        (Lang::De, "unknown") => "unbekannt".into(),
        (Lang::Fr, "high") => "haut".into(),
        (Lang::Fr, "low") => "bas".into(),
        (Lang::Fr, "unknown") => "inconnu".into(),
        (Lang::Es, "high") => "alto".into(),
        (Lang::Es, "low") => "bajo".into(),
        (Lang::Es, "unknown") => "desconocido".into(),
        (Lang::En, "high") => "high".into(),
        (Lang::En, "low") => "low".into(),
        (Lang::En, "unknown") => "unknown".into(),
        _ => level.to_string(),
    }
}

/// 组件名称本地化（简体/繁体优先使用包内 `name_zh`，其余国际语言使用标准英文器件名）。
pub fn component_name(lang: Lang, key: &str, name_en: &str, name_zh: Option<&str>) -> String {
    if !matches!(lang, Lang::Zh | Lang::ZhTw) {
        return match key {
            "mcu" => "MCU".into(),
            _ => name_en.to_string(),
        };
    }
    if let Some(zh) = name_zh.filter(|s| !s.is_empty()) {
        return zh.to_string();
    }
    match key {
        "passive.capacitor" | "capacitor" => "电容".into(),
        "passive.dc_source" | "dc-source" => "直流电压源".into(),
        "indicator.led" | "led" => "发光二极管 (LED)".into(),
        "indicator.push_button" | "push-button" => "轻触按键".into(),
        "passive.resistor" | "resistor" => "电阻".into(),
        "display.ssd1306" | "ssd1306" => "OLED 128×64 显示屏".into(),
        "mcu" => "微控制器 (MCU)".into(),
        _ => name_en.to_string(),
    }
}

/// 组件参数名称本地化（中英文都给出紧凑易读的标签，避免属性栏溢出或显示下划线键名）。
pub fn param_label(lang: Lang, key: &str, fallback_desc: &str) -> String {
    const PARAMS: &[(&str, &str, &str)] = &[
        ("resistance", "阻值", "Resistance"),
        ("tolerance_percent", "容差", "Tolerance"),
        ("power_rating_w", "额定功率", "Power rating"),
        ("capacitance", "容值", "Capacitance"),
        ("esr_ohm", "等效串联电阻", "ESR"),
        ("initial_voltage", "初始电压", "Initial voltage"),
        ("voltage", "电压", "Voltage"),
        ("series_resistance_ohm", "串联内阻", "Series resistance"),
        ("forward_voltage_v", "正向压降", "Forward voltage"),
        ("rated_current_a", "额定电流", "Rated current"),
        ("on_resistance_ohm", "导通电阻", "On resistance"),
        ("off_resistance_ohm", "关断电阻", "Off resistance"),
        ("bounce_ms", "抖动时间", "Bounce time"),
        ("address", "I²C 地址", "I²C address"),
        ("width", "宽度", "Width"),
        ("height", "高度", "Height"),
    ];
    if let Some(&(_, zh, en)) = PARAMS.iter().find(|(k, _, _)| *k == key) {
        return if matches!(lang, Lang::Zh | Lang::ZhTw) { zh.into() } else { en.into() };
    }
    if matches!(lang, Lang::Zh | Lang::ZhTw) && !fallback_desc.is_empty() {
        fallback_desc.to_string()
    } else {
        key.to_string()
    }
}

/// 常见通用引脚名称本地化（中文模式下保留原始引脚号并附中文含义，MCU 引脚如 `P3.4` 原样保留）。
pub fn pin_label(lang: Lang, pin_id: &str) -> String {
    if !matches!(lang, Lang::Zh | Lang::ZhTw) {
        return pin_id.to_string();
    }
    match pin_id {
        "pos" => "pos（正极）".into(),
        "neg" => "neg（负极）".into(),
        "anode" => "anode（阳极）".into(),
        "cathode" => "cathode（阴极）".into(),
        _ => pin_id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::shortcuts::SHORTCUTS;

    #[test]
    fn english_covers_all_shortcut_actions() {
        let mut missing = Vec::new();
        for s in SHORTCUTS {
            let en = t(Lang::En, s.action);
            if en == s.action {
                missing.push(s.action);
            }
        }
        assert!(missing.is_empty(), "缺英文翻译：{missing:?}");
    }

    #[test]
    fn zh_is_identity() {
        assert_eq!(t(Lang::Zh, "保存"), "保存");
        assert_eq!(t(Lang::En, "保存"), "Save");
        assert_eq!(t(Lang::En, "不存在的词"), "不存在的词");
    }
}

/// 状态消息本地化：先精确查字典，再做短语替换（动态消息如 "已导出网表 /x/y"）。
///
/// 这是"状态栏/事件日志"的兜底：业务代码仍写中文文案（单一真源），
/// 英文模式下在展示层翻译；新增文案记得往 MESSAGES 补一条。
/// ERC 诊断消息全语种本地化（覆盖全部 6 类 ERC 规则 × 8 种主流语言）。
fn localize_erc(lang: Lang, text: &str) -> Option<String> {
    // 1) "{el} 的引脚 {pin} 悬空（未连线）"
    if let Some(rest) = text.strip_suffix(" 悬空（未连线）") {
        if let Some((el, pin)) = rest.split_once(" 的引脚 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("{el} 的腳位 {pin} 懸空（未連線）"),
                Lang::En => format!("Pin {pin} of {el} is floating (unconnected)"),
                Lang::Ja => format!("{el} のピン {pin} が未接続（フローティング）です"),
                Lang::Ko => format!("{el}의 핀 {pin}이(가) 연결되지 않음 (플로팅)"),
                Lang::De => format!("Pin {pin} von {el} ist unbeschaltet (Floating)"),
                Lang::Fr => format!("La broche {pin} de {el} est flottante (non connectée)"),
                Lang::Es => format!("El pin {pin} de {el} está flotante (sin conectar)"),
            });
        }
    }
    // 2) "{el}：组件包 {pkg} 不能导出网表"
    if let Some(rest) = text.strip_suffix(" 不能导出网表") {
        if let Some((el, pkg)) = rest.split_once("：组件包 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("{el}：元件包 {pkg} 無法匯出網表"),
                Lang::En => format!("{el}: package {pkg} cannot export netlist"),
                Lang::Ja => format!("{el}: パッケージ {pkg} はネットリストを出力できません"),
                Lang::Ko => format!("{el}: 패키지 {pkg}은(는) 넷리스트를 내보낼 수 없음"),
                Lang::De => format!("{el}: Paket {pkg} kann keine Netzliste exportieren"),
                Lang::Fr => format!("{el} : le composant {pkg} ne peut pas exporter la netlist"),
                Lang::Es => format!("{el}: el paquete {pkg} no puede exportar la netlist"),
            });
        }
    }
    // 3) "网 {name} 只有 {n} 个端点"
    if let Some(rest) = text.strip_prefix("网 ").and_then(|s| s.strip_suffix(" 个端点")) {
        if let Some((net, n)) = rest.split_once(" 只有 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("網路 {net} 只有 {n} 個端點"),
                Lang::En => format!("Net {net} has only {n} endpoint(s)"),
                Lang::Ja => format!("ネット {net} の接続端が {n} 個しかありません"),
                Lang::Ko => format!("네트 {net}에 단자가 {n}개뿐입니다"),
                Lang::De => format!("Netz {net} hat nur {n} Anschluss"),
                Lang::Fr => format!("Le réseau {net} n'a que {n} extrémité"),
                Lang::Es => format!("La red {net} solo tiene {n} extremo(s)"),
            });
        }
    }
    // 4) "网 {name} 存在多个推挽驱动，可能冲突：{desc}"
    if let Some(rest) = text.strip_prefix("网 ") {
        if let Some((net, desc)) = rest.split_once(" 存在多个推挽驱动，可能冲突：") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("網路 {net} 存在多個推挽驅動，可能衝突：{desc}"),
                Lang::En => format!("Net {net} has multiple push-pull drivers (conflict): {desc}"),
                Lang::Ja => format!("ネット {net} に複数のプッシュプル駆動が競合しています: {desc}"),
                Lang::Ko => format!("네트 {net}에 푸시풀 드라이버 충돌 가능: {desc}"),
                Lang::De => format!("Netz {net} hat mehrere Push-Pull-Treiber (Konflikt): {desc}"),
                Lang::Fr => format!("Conflit de sorties push-pull sur {net} : {desc}"),
                Lang::Es => format!("Conflicto de drivers push-pull en red {net}: {desc}"),
            });
        }
    }
    // 5) "总线 {bus} 的成员网 {m} 不存在"
    if let Some(rest) = text.strip_prefix("总线 ").and_then(|s| s.strip_suffix(" 不存在")) {
        if let Some((bus, m)) = rest.split_once(" 的成员网 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("匯流排 {bus} 的成員網路 {m} 不存在"),
                Lang::En => format!("Bus {bus} member net {m} does not exist"),
                Lang::Ja => format!("バス {bus} のメンバーネット {m} が存在しません"),
                Lang::Ko => format!("버스 {bus}의 멤버 네트 {m}이(가) 없습니다"),
                Lang::De => format!("Bus {bus}: Mitgliedsnetz {m} existiert nicht"),
                Lang::Fr => format!("Le réseau membre {m} du bus {bus} n'existe pas"),
                Lang::Es => format!("La red miembro {m} del bus {bus} no existe"),
            });
        }
    }
    // 6) "网 {name} 引用了不存在的元件 {id}"
    if let Some(rest) = text.strip_prefix("网 ") {
        if let Some((net, id)) = rest.split_once(" 引用了不存在的元件 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("網路 {net} 引用了不存在的元件 {id}"),
                Lang::En => format!("Net {net} references missing component {id}"),
                Lang::Ja => format!("ネット {net} が存在しない部品 {id} を参照しています"),
                Lang::Ko => format!("네트 {net}이(가) 없는 부품 {id}을(를) 참조합니다"),
                Lang::De => format!("Netz {net} verweist auf fehlendes Bauteil {id}"),
                Lang::Fr => format!("Le réseau {net} référence un composant absent {id}"),
                Lang::Es => format!("La red {net} referencia al componente inexistente {id}"),
            });
        }
    }
    None
}

pub fn localize(lang: Lang, text: &str) -> String {
    if lang == Lang::Zh {
        return text.to_string();
    }
    if let Some(erc_msg) = localize_erc(lang, text) {
        return erc_msg;
    }
    let exact = t(lang, text);
    if exact != text {
        return exact;
    }
    if lang == Lang::ZhTw {
        return text.to_string();
    }
    let mut out = text.to_string();
    for (zh, en) in MESSAGE_PHRASES {
        if out.contains(zh) {
            out = out.replace(zh, en);
        }
    }
    out
}

/// 状态消息的短语替换表（按"长短语优先"匹配）。
pub const MESSAGE_PHRASES: &[(&str, &str)] = &[
    ("（端点手柄可脱线/改接）", " (endpoint handle: detach/reattach)"),
    ("（拖动改走线：拖段/拖拐点，Delete 断开）", " (drag segment/corner to reroute; Delete disconnects)"),
    ("：拖动主干改变走线（分支随主干）", ": drag trunk to reroute (branches follow)"),
    (" 拉线：松在目标引脚上连接（Esc 取消）", " wire: release on a target pin to connect (Esc cancels)"),
    ("，再点目标引脚", ", then click target pin"),
    ("（文件→返回上级图纸）", " (File → Go to parent sheet)"),
    ("（有自动保存：文件→恢复自动保存）", " (autosave available: File → Restore autosave)"),
    ("（建议另存/保存场景）", " (save the scene to keep it)"),
    ("（请跨元件连线）", " (wire across components)"),
    ("（X 轴）", " (X axis)"),
    ("简体中文", "Simplified Chinese"),
    ("繁體中文", "Traditional Chinese"),
    ("日本語", "Japanese"),
    ("重命名连线：输入新网名，回车确认", "Renaming net: type a name, Enter to confirm"),
    ("同一元件内两引脚相连：暂不支持", "Pins on the same component are not supported"),
    ("没有 circuit-trace：先跑 `zs test <case> --circuit-trace <file>`", "No circuit-trace: run `zs test <case> --circuit-trace <file>` first"),
    ("连线已取消（点引脚开始）", "Wire canceled (click a pin to start)"),
    ("未落在引脚上：未连线", "Not on a pin: not connected"),
    ("端点回到原引脚：无变化", "Endpoint back on original pin: no change"),
    ("已从自动保存恢复", "Restored from autosave"),
    ("没有可恢复的自动保存", "No autosave to restore"),
    ("先选中一条线，再放网络标签", "Select a wire, then place a net label"),
    ("先选中元件再镜像", "Select elements before mirroring"),
    ("已镜像选中元件", "Mirrored selection"),
    ("对齐需要至少选中 2 个元件", "Align needs at least 2 elements"),
    ("分布需要至少选中 3 个元件", "Distribute needs at least 3 elements"),
    ("自动布线：没有可布的网", "Auto-route: no routable nets"),
    ("A* 自动布线完成：", "A* auto-route done: "),
    (" 条，", " routed, "),
    (" 条失败", " failed"),
    (" 条连线", " nets"),
    ("自动布线：", "Auto-route: "),
    ("已导出网表 ", "Exported netlist "),
    ("已导出 SVG ", "Exported SVG "),
    ("已导出 PDF ", "Exported PDF "),
    ("已导出 KiCad ", "Exported KiCad "),
    ("已导出 EasyEDA ", "Exported EasyEDA "),
    ("已导出 SPICE ", "Exported SPICE "),
    ("已导出 BOM ", "Exported BOM "),
    ("已导出波形 ", "Exported waveform "),
    ("已导出 ", "Exported "),
    ("已连线 → 网 ", "Connected → net "),
    ("已脱线：", "Detached: "),
    (" 从网 ", " from net "),
    (" 断开", " disconnected"),
    ("已改接 ", "Reconnected "),
    ("已断开 ", "Disconnected "),
    ("已重命名 ", "Renamed "),
    (" 已存在", " already exists"),
    ("网名不能为空", "Net name cannot be empty"),
    ("网名 ", "Net name "),
    ("无问题", "No issues"),
    ("已放置总线 ", "Placed bus "),
    ("已放置文本 ", "Placed text "),
    ("已删除总线 ", "Deleted bus "),
    ("已放置网络标签 ", "Placed net label "),
    ("已切换为远程标签接线：", "Switched to remote label: "),
    ("已切换为实体走线：", "Switched to physical wire: "),
    ("已移动远程标签 ", "Moved remote label "),
    ("已重命名网络为 ", "Renamed net to "),
    ("（拖拽移动 · 按 E 编辑）", " (drag to move · E to edit)"),
    ("选择 IC/NFC 卡片测试数据文件 (.json/.csv/.txt)", "Choose IC/NFC card test data (.json/.csv/.txt)"),
    ("加载卡片数据失败：", "Failed to load card data: "),
    ("张 IC/NFC 卡片测试数据", " IC/NFC test cards"),
    ("RC522 刷卡触发：", "RC522 card tap: "),
    (" · 输入缓冲：", " · buffer: "),
    ("· 输入缓冲：", "· buffer: "),
    ("键盘按下 ", "Key pressed "),
    ("实时采集中 · ", "Capturing · "),
    ("正在请求 ", "Requesting "),
    ("curl 执行失败：", "curl failed: "),
    ("读取失败：", "Read failed: "),
    ("连接失败：", "Connection failed: "),
    ("响应：", "Response: "),
    ("协议仿真器已发送：", "Protocol frame sent: "),
    ("已加载 ", "Loaded "),
    ("{} 项", "{} item(s)"),
    ("已放置 ", "Placed "),
    ("已切换芯片型号：", "Switched MCU model: "),
    ("已加载固件 ", "Loaded firmware "),
    ("已加载示例 ", "Loaded example "),
    ("已打开项目 ", "Opened project "),
    ("仿真通过", "simulation passed"),
    ("电路已求解", "circuit solved"),
    ("请确认固件格式与芯片型号匹配", "check firmware format and MCU model"),
    ("运行固件失败：", "Firmware run failed: "),
    ("请先上传固件文件（.hex / .bin / .elf）", "Upload a firmware file (.hex / .bin / .elf) first"),
    ("找不到固件文件：", "Firmware file not found: "),
    ("无法启动 ", "Failed to launch "),
    ("正在仿真 ", "Simulating "),
    ("无效数值：", "Invalid value: "),
    ("已停止仿真", "Simulation stopped"),
    ("亿指令", "00M insns"),
    ("万指令", "0k insns"),
    (" 指令", " insns"),
    ("写出仿真网表失败：", "Failed to write simulation netlist: "),
    ("固件仿真完成：", "Firmware simulation done: "),
    ("电路已求解（该架构离线联合仿真待接）", "circuit solved (offline cosim pending for this arch)"),
    ("运行固件失败：请确认 ", "Firmware run failed: check "),
    (" 格式正确（.hex/.bin/.elf）", " format (.hex/.bin/.elf)"),
    (" 条指令 · ", " instructions · "),
    (" · 求解 ", " · solved "),
    (" 次", " time(s)"),
    ("已放置", "Placed "),
    ("全局网络标签 ", "global net label "),
    ("本地网络标签 ", "local net label "),
    ("网络标签 ", " net label "),
    ("全局", "global"),
    ("本地", "local"),
    ("已删除 ", "Deleted "),
    ("进入子图 ", "Entered sheet "),
    ("返回上级图纸（层级 ", "Back to parent sheet (depth "),
    (" 层）", ")"),
    ("打开子图失败：", "Failed to open sheet: "),
    ("网格 = ", "Grid = "),
    ("图纸 = ", "Sheet = "),
    ("已添加探针 ", "Added probe "),
    ("已移除探针 ", "Removed probe "),
    ("跳转到 ERC：", "Jump to ERC: "),
    ("拖动连线 ", "Drag wire "),
    ("移动主干 ", "Move trunk "),
    ("移动连线 ", "Move wire "),
    ("，推开 ", ", pushing "),
    (" 条相邻走线", " adjacent wire(s)"),
    ("选中连线 ", "Selected net "),
    ("（拖动网名可沿导线滑动）", " (drag the net name to slide it along the wire)"),
    ("选中总线 ", "Selected bus "),
    ("（Delete 删除）", " (Delete to remove)"),
    ("连线起点 ", "Wire start "),
    ("已连到 ", "Connected to "),
    ("；继续点下一引脚（Esc 结束）", "; click the next pin to continue (Esc to finish)"),
    ("定位引脚 ", "Zoom to pin "),
    ("引脚 ", "Pin "),
    ("：拖动拉出连线", ": drag to draw a wire"),
    ("多端网 ", "Multi-pin net "),
    ("拖到画布放置 ", "Drag to canvas to place "),
    ("时间轴跳到样本 ", "Timeline jumped to sample "),
    (" 个 · 场景已加载", " · scene loaded"),
    ("· 场景已加载", "· scene loaded"),
    ("组件包 ", "Packages "),
    (" 参数 ", " param "),
    (" 已恢复默认", " reset to default"),
    ("已保存", "Saved"),
    ("无问题", "No issues"),
    ("项", "items"),
    ("重新加载：P2 接文件对话框", "Reload: P2 file dialog pending"),
    ("无障碍：高对比主题 + 全键盘操作；屏幕阅读器语义待组件层迁移", "Accessibility: high-contrast theme + full keyboard control; screen-reader semantics pending component-layer migration"),
    ("原理图编辑器 · GPUI Kit 0.11 · ZSCH/1 · 组件包驱动", "Schematic Editor · GPUI Kit 0.11 · ZSCH/1 · package-driven"),
    // 文件写入 / 导出错误（中段是路径，拆成"前缀 + 尾缀"两段）
    ("写波形失败：", "Failed to write waveform: "),
    ("找不到 ECharts 资源：", "ECharts asset not found: "),
    ("写 ", "Failed to write "),
    (" 失败：", ": "),
    // 重命名浮层（动态网名后缀）
    ("重命名连线 · 当前 ", "Rename net · current "),
    ("重命名 ", "Rename "),
    // 兜底：动态起点 "从 R1·1 拉线…"（必须排在所有含"从"的短语之后）
    ("从 ", "From "),
];

#[cfg(test)]
mod localize_tests {
    use super::*;

    #[test]
    fn message_phrases_translate_dynamic_status() {
        assert_eq!(localize(Lang::En, "已导出网表 /tmp/a.znet.json"), "Exported netlist /tmp/a.znet.json");
        assert_eq!(localize(Lang::En, "已放置 R3"), "Placed R3");
        assert_eq!(localize(Lang::En, "网名不能为空"), "Net name cannot be empty");
        let init = format!("{} 6 {} · {}", "组件包", "个", "场景已加载");
        let _ = init;
        assert_eq!(localize(Lang::En, "组件包 6 个 · 场景已加载"), "Packages 6 · scene loaded");
        assert_eq!(localize(Lang::Zh, "已放置 R3"), "已放置 R3");
    }

    #[test]
    fn chrome_keys_have_english() {
        for key in [
            "原理图编辑器", "旋转", "亮度", "参数", "无问题", "组件包", "场景已加载",
            "右键网络 → 添加探针，波形显示在这里", "未选中元件", "已选中", "宽度", "高度", "子图", "标签", "总线",
            "事件:", "样本", "窗口", "事件驱动", "选中", "条连线", "未保存",
        ] {
            assert_ne!(t(Lang::En, key), key, "缺英文翻译：{key}");
        }
    }

    /// 汉字/CJK 标点检测：英文模式的产物里不应再出现。
    fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
    }

    /// `src/app/input.rs` 里写进 `self.status` 的每一条文案。
    ///
    /// 这些行仍以中文为单一真源（由状态栏 `localize` 在展示层翻译），
    /// 所以这里按 `format!` 的结果逐条钉死英文产物：一旦有人新增状态文案却忘了补词条，
    /// 这个测试会先红，而不是等英文模式漏出中文。
    #[test]
    fn input_status_messages_are_localized() {
        let cases: &[(&str, &str)] = &[
            ("连线起点 R1·1，再点目标引脚", "Wire start R1·1, then click target pin"),
            ("已连到 R2·1；继续点下一引脚（Esc 结束）", "Connected to R2·1; click the next pin to continue (Esc to finish)"),
            ("同一元件内两引脚相连：暂不支持（请跨元件连线）", "Pins on the same component are not supported (wire across components)"),
            ("连线已取消（点引脚开始）", "Wire canceled (click a pin to start)"),
            ("重命名连线：输入新网名，回车确认", "Renaming net: type a name, Enter to confirm"),
            ("选中总线 VCC（Delete 删除）", "Selected bus VCC (Delete to remove)"),
            ("拖动连线 N1（端点手柄可脱线/改接）", "Drag wire N1 (endpoint handle: detach/reattach)"),
            ("选中连线 N1（拖动改走线：拖段/拖拐点，Delete 断开）", "Selected net N1 (drag segment/corner to reroute; Delete disconnects)"),
            ("已取消拖放", "Drop canceled"),
            ("已取消拖动", "Drag canceled"),
            ("布线模式：45°", "Routing: 45°"),
            ("布线模式：正交", "Routing: orthogonal"),
            ("显示网格", "Show grid"),
            ("隐藏网格", "Hide grid"),
        ];
        for (zh, want) in cases {
            let got = localize(Lang::En, zh);
            assert_eq!(got, *want, "输入/状态栏文案英文不对：{zh}");
            assert!(!has_cjk(&got), "英文模式仍残留中文：{got}");
        }
    }

    /// 菜单栏 / 右键菜单 / 面板标题：这些走 `t()` 精确查表，缺一条就会在英文模式漏中文。
    #[test]
    fn menus_and_panels_are_localized() {
        for key in [
            "左对齐", "水平居中", "右对齐", "顶对齐", "垂直居中", "底对齐", "水平等距", "垂直等距",
            "水平镜像", "重新加载场景", "导出波形 HTML", "返回上级图纸", "恢复自动保存",
            "服务", "退出 zhul-simulation", "zhul-simulation · GPUI 原理图编辑器 · ZSCH/1",
            "移除探针", "添加仿真探针", "放置网络标签（本地）", "放置网络标签（全局）",
            "双击", "放置总线", "删除总线", "原理图画布", "查找位号 / 网名", "探针",
            "悬空", "场景已修改", "已导出", "右键菜单",
            "交叉选择（右→左）", "窗选（左→右）",
            "还没有探针：右键网络 → 添加仿真探针",
            "中文",
        ] {
            let en = t(Lang::En, key);
            assert_ne!(en, key, "缺英文翻译：{key}");
            assert!(!has_cjk(&en), "词条仍含中文：{key} → {en}");
        }
        // 语言名是"自带语境"的词条：中文模式仍显示自称，英文模式才译成 Chinese
        assert_eq!(t(Lang::Zh, "中文"), "中文");
        assert_eq!(t(Lang::En, "中文"), "Chinese");
        assert_eq!(t(Lang::En, "English"), "English");
    }

    /// 带动态参数的状态文案：整句过 `localize` 后必须整句英文。
    #[test]
    fn dynamic_status_with_arguments_is_localized() {
        let cases: &[(&str, &str)] = &[
            ("移动主干 N1 → 40，推开 2 条相邻走线", "Move trunk N1 → 40, pushing 2 adjacent wire(s)"),
            ("移动连线 N1 → (40, 20)", "Move wire N1 → (40, 20)"),
            ("从 R1·1 拉线：松在目标引脚上连接（Esc 取消）", "From R1·1 wire: release on a target pin to connect (Esc cancels)"),
            ("定位引脚 R1", "Zoom to pin R1"),
            ("已放置全局网络标签 N1", "Placed global net label N1"),
            ("已放置本地网络标签 N1", "Placed local net label N1"),
            ("返回上级图纸（层级 2 层）", "Back to parent sheet (depth 2)"),
            ("A* 自动布线完成：3 条，2 条失败", "A* auto-route done: 3 routed, 2 failed"),
            ("写 /tmp/a.znet.json 失败：permission denied", "Failed to write /tmp/a.znet.json: permission denied"),
            ("写波形失败：disk full", "Failed to write waveform: disk full"),
            ("找不到 ECharts 资源：assets/viz/echarts.min.js", "ECharts asset not found: assets/viz/echarts.min.js"),
            ("重命名 N1", "Rename N1"),
            ("重命名连线 · 当前 N1", "Rename net · current N1"),
        ];
        for (zh, want) in cases {
            let got = localize(Lang::En, zh);
            assert_eq!(got, *want, "动态状态英文不对：{zh}");
            assert!(!has_cjk(&got), "英文模式仍残留中文：{got}");
        }
    }

    /// `EditorEvent::ToolChanged` 载的是中文原文（`选择`/`连线`），
    /// 但事件展示层会再过一次 `t()`；这里钉住"英文模式下不残留中文"，
    /// 避免再次出现"事件日志漏出中文工具名"的回归。
    #[test]
    fn tool_changed_event_labels_are_localized() {
        use crate::app::events::EditorEvent;
        for tool in ["选择", "连线", "放置", "平移"] {
            let en = EditorEvent::ToolChanged(tool).label_lang(Lang::En);
            assert!(!has_cjk(&en), "工具切换事件未翻译：{en}");
            let zh = EditorEvent::ToolChanged(tool).label_lang(Lang::Zh);
            assert!(has_cjk(&zh), "中文模式应保留中文：{zh}");
        }
    }

    #[test]
    fn levels_components_and_params_are_localized() {
        assert_eq!(level_label(Lang::Zh, "high"), "高");
        assert_eq!(level_label(Lang::Zh, "low"), "低");
        assert_eq!(level_label(Lang::Zh, "unknown"), "不确定");
        assert_eq!(level_label(Lang::En, "unknown"), "unknown");

        for (id, en) in [
            ("passive.capacitor", "Capacitor"),
            ("passive.dc_source", "DC Voltage Source"),
            ("indicator.led", "LED"),
            ("indicator.push_button", "Push Button"),
            ("passive.resistor", "Resistor"),
            ("display.ssd1306", "SSD1306 OLED 128x64"),
            ("mcu", "MCU"),
        ] {
            let zh = component_name(Lang::Zh, id, en, None);
            assert!(has_cjk(&zh), "组件 {id} 中文名缺汉字：{zh}");
            let got_en = component_name(Lang::En, id, en, Some(&zh));
            assert!(!has_cjk(&got_en), "组件 {id} 英文名含汉字：{got_en}");
        }

        for key in [
            "resistance", "tolerance_percent", "power_rating_w",
            "capacitance", "esr_ohm", "initial_voltage",
            "voltage", "series_resistance_ohm",
            "forward_voltage_v", "rated_current_a",
            "on_resistance_ohm", "off_resistance_ohm", "bounce_ms",
            "address", "width", "height",
        ] {
            let zh = param_label(Lang::Zh, key, "");
            let en = param_label(Lang::En, key, "");
            assert!(has_cjk(&zh), "参数 {key} 缺中文：{zh}");
            assert!(!has_cjk(&en), "参数 {key} 英文含中文：{en}");
        }

        assert_eq!(pin_label(Lang::Zh, "anode"), "anode（阳极）");
        assert_eq!(pin_label(Lang::En, "anode"), "anode");
        assert_eq!(pin_label(Lang::Zh, "P3.4"), "P3.4");
    }

    #[test]
    fn erc_messages_localized_for_all_8_languages() {
        let samples = [
            "U1 的引脚 PA0 悬空（未连线）",
            "F1：组件包 custom_part 不能导出网表",
            "网 N1 只有 1 个端点",
            "网 V33 存在多个推挽驱动，可能冲突：U1.PA0(pushpull_high), U2.PB1(pushpull_low)",
            "总线 D[0..3] 的成员网 D2 不存在",
            "网 N2 引用了不存在的元件 U9",
        ];
        for lang in Lang::ALL.iter().copied() {
            for s in samples {
                let out = localize(lang, s);
                if lang != Lang::Zh {
                    assert_ne!(out, s, "语种 {:?} 缺少 ERC 翻译：{s}", lang);
                }
            }
        }
    }
}
