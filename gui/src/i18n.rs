//! 多语言：覆盖全部 8 种语言（简体中文 / 繁體中文 / English / 日本語 / 한국어 / Deutsch / Français / Español）
//! 的界面文案、动态状态消息、ERC 诊断、组件名称、参数与引脚本地化。

use crate::app::settings::Lang;

/// 8 语种静态界面词典：
/// `(简体中文, 繁體中文, English, 日本語, 한국어, Deutsch, Français, Español)`
type Row8 = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str);

const DICT: &[Row8] = &[
    // ── 菜单栏 / 通用 ────────────────────────────────────────────────
    ("文件", "檔案", "File", "ファイル", "파일", "Datei", "Fichier", "Archivo"),
    ("编辑", "編輯", "Edit", "編集", "편집", "Bearbeiten", "Édition", "Editar"),
    ("视图", "檢視", "View", "表示", "보기", "Ansicht", "Affichage", "Ver"),
    ("帮助", "說明", "Help", "ヘルプ", "도움말", "Hilfe", "Aide", "Ayuda"),
    ("已保存", "已儲存", "Saved", "保存済み", "저장됨", "Gespeichert", "Enregistré", "Guardado"),
    ("未保存", "未儲存", "Unsaved", "未保存", "저장 안 됨", "Ungespeichert", "Non enregistré", "Sin guardar"),
    ("没有可撤销的操作", "沒有可復原的操作", "Nothing to undo", "元に戻す操作がありません", "실행 취소할 작업 없음", "Nichts rückgängig zu machen", "Rien à annuler", "Nada que deshacer"),
    ("已撤销", "已復原", "Undone", "元に戻しました", "실행 취소됨", "Rückgängig gemacht", "Annulé", "Deshecho"),
    ("没有可重做的操作", "沒有可重做的操作", "Nothing to redo", "やり直す操作がありません", "다시 실행할 작업 없음", "Nichts zu wiederholen", "Rien à rétablir", "Nada que rehacer"),
    ("已重做", "已重做", "Redone", "やり直しました", "다시 실행됨", "Wiederholt", "Rétabli", "Rehecho"),
    ("适合窗口", "適合視窗", "Fit to window", "ウィンドウに合わせる", "창에 맞추기", "An Fenster anpassen", "Ajuster à la fenêtre", "Ajustar a la ventana"),
    ("适合", "適合畫面", "Fit", "全体表示", "화면 맞춤", "Einpassen", "Ajuster", "Ajustar"),
    ("不能把引脚连到自己", "不能把腳位連到自己", "Cannot connect a pin to itself", "同じピン同士は接続できません", "같은 핀에 연결할 수 없습니다", "Pin kann nicht mit sich selbst verbunden werden", "Impossible de relier une broche à elle-même", "No se puede conectar un pin consigo mismo"),
    ("已经是顶层图纸", "已經是頂層圖紙", "Already at the top sheet", "すでに最上位シートです", "이미 최상위 시트입니다", "Bereits auf dem obersten Blatt", "Déjà sur la feuille principale", "Ya está en la hoja superior"),
    ("撤销", "復原", "Undo", "元に戻す", "실행 취소", "Rückgängig", "Annuler", "Deshacer"),
    ("重做", "重做", "Redo", "やり直し", "다시 실행", "Wiederholen", "Rétablir", "Rehacer"),
    ("旋转", "旋轉", "Rotate", "回転", "회전", "Drehen", "Pivoter", "Rotar"),
    ("删除", "刪除", "Delete", "削除", "삭제", "Löschen", "Supprimer", "Eliminar"),
    ("保存", "儲存", "Save", "保存", "저장", "Speichern", "Enregistrer", "Guardar"),
    ("退出", "結束", "Quit", "終了", "종료", "Beenden", "Quitter", "Salir"),
    ("导出网表", "匯出網表", "Export netlist", "ネットリスト出力", "넷리스트 내보내기", "Netzliste exportieren", "Exporter la netlist", "Exportar netlist"),
    ("导出 SVG", "匯出 SVG", "Export SVG", "SVG 出力", "SVG 내보내기", "SVG exportieren", "Exporter SVG", "Exportar SVG"),
    ("导出 PDF", "匯出 PDF", "Export PDF", "PDF 出力", "PDF 내보내기", "PDF exportieren", "Exporter PDF", "Exportar PDF"),
    ("选择", "選取", "Select", "選択", "선택", "Auswahl", "Sélection", "Seleccionar"),
    ("放置", "放置", "Place", "配置", "배치", "Platzieren", "Placer", "Colocar"),
    ("连线", "連線", "Wire", "配線", "배선", "Verdrahten", "Câbler", "Cablear"),
    ("平移", "平移", "Pan", "移動", "이동", "Verschieben", "Déplacer", "Mover"),
    // ── 导入 / 热重载 / 剪贴板 (Milestone D/E) ────────────────────────
    ("导入", "匯入", "Import", "インポート", "가져오기", "Importieren", "Importer", "Importar"),
    ("重载", "重載", "Reload", "再読込", "새로고침", "Neu laden", "Recharger", "Recargar"),
    ("导入 KiCad…", "匯入 KiCad…", "Import KiCad…", "KiCad をインポート…", "KiCad 가져오기…", "KiCad importieren…", "Importer KiCad…", "Importar KiCad…"),
    ("导入立创EDA…", "匯入立創EDA…", "Import EasyEDA…", "EasyEDA をインポート…", "EasyEDA 가져오기…", "EasyEDA importieren…", "Importer EasyEDA…", "Importar EasyEDA…"),
    ("导入元器件包…", "匯入元件包…", "Import Component Package…", "部品パッケージをインポート…", "부품 패키지 가져오기…", "Bauteilpaket importieren…", "Importer un paquet de composants…", "Importar paquete de componentes…"),
    ("重新加载器件库", "重新載入元件庫", "Reload Component Library", "部品ライブラリを再読込", "부품 라이브러리 새로고침", "Bauteilbibliothek neu laden", "Recharger la bibliothèque", "Recargar biblioteca de componentes"),
    ("已重新加载器件库", "已重新載入元件庫", "Component library reloaded", "部品ライブラリを再読込しました", "부품 라이브러리를 새로고침했습니다", "Bauteilbibliothek neu geladen", "Bibliothèque rechargée", "Biblioteca recargada"),
    ("已导入元器件包", "已匯入元件包", "Imported component package", "部品パッケージをインポートしました", "부품 패키지를 가져왔습니다", "Bauteilpaket importiert", "Paquet importé", "Paquete importado"),
    ("导入元器件包失败", "匯入元件包失敗", "Failed to import component package", "部品パッケージのインポート失敗", "부품 패키지 가져오기 실패", "Import des Bauteilpakets fehlgeschlagen", "Échec de l'import du paquet", "Error al importar paquete"),
    ("已导入 KiCad", "已匯入 KiCad", "Imported KiCad", "KiCad をインポートしました", "KiCad를 가져왔습니다", "KiCad importiert", "KiCad importé", "KiCad importado"),
    ("已导入立创EDA", "已匯入立創EDA", "Imported EasyEDA", "EasyEDA をインポートしました", "EasyEDA를 가져왔습니다", "EasyEDA importiert", "EasyEDA importé", "EasyEDA importado"),
    ("导入 KiCad 失败", "匯入 KiCad 失敗", "Failed to import KiCad", "KiCad インポート失敗", "KiCad 가져오기 실패", "KiCad-Import fehlgeschlagen", "Échec d'import KiCad", "Error al importar KiCad"),
    ("导入立创EDA 失败", "匯入立創EDA 失敗", "Failed to import EasyEDA", "EasyEDA インポート失敗", "EasyEDA 가져오기 실패", "EasyEDA-Import fehlgeschlagen", "Échec d'import EasyEDA", "Error al importar EasyEDA"),
    ("复制 (JSON)", "複製 (JSON)", "Copy (JSON)", "コピー (JSON)", "복사 (JSON)", "Kopieren (JSON)", "Copier (JSON)", "Copiar (JSON)"),
    ("粘贴", "貼上", "Paste", "貼り付け", "붙여넣기", "Einfügen", "Coller", "Pegar"),
    ("请先选中要复制的元件", "請先選取要複製的元件", "Select components to copy first", "先にコピーする部品を選択してください", "먼저 복사할 부품을 선택하세요", "Zuerst zu kopierende Bauteile auswählen", "Sélectionnez d'abord des composants à copier", "Seleccione primero componentes para copiar"),
    ("剪贴板中没有可粘贴的元件数据", "剪貼簿中沒有可貼上的元件資料", "No component data in clipboard", "クリップボードに貼り付け可能な部品データがありません", "클립보드에 붙여넣을 부품 데이터가 없습니다", "Keine Bauteildaten in der Zwischenablage", "Aucune donnée de composant dans le presse-papiers", "No hay datos de componentes en el portapapeles"),
    ("粘贴失败", "貼上失敗", "Paste failed", "貼り付け失敗", "붙여넣기 실패", "Einfügen fehlgeschlagen", "Échec du collage", "Error al pegar"),
    ("已放置电源/地", "已放置電源/地", "Placed power/GND", "電源/GND を配置しました", "전원/접지 배치됨", "Strom/Masse platziert", "Alimentation/Masse placée", "Alimentación/Tierra colocada"),
    ("放置电源/地", "放置電源/地", "Place Power / GND", "電源 / GND を配置", "전원 / 접지 배치", "Strom / Masse platzieren", "Placer Alimentation / Masse", "Colocar Alimentación / Tierra"),
    // ── ERC 控件 / 协议发送 / 双游标 (Milestone D/E) ───────────────────
    ("发送", "傳送", "Send", "送信", "전송", "Senden", "Envoyer", "Enviar"),
    ("忽略", "忽略", "Ignore", "無視", "무시", "Ignorieren", "Ignorer", "Ignorar"),
    ("展开全部", "展開全部", "Expand all", "すべて展開", "모두 펼치기", "Alle ausklappen", "Tout développer", "Expandir todo"),
    ("原理图", "原理圖", "Schematic", "回路図", "회로도", "Schaltplan", "Schéma", "Esquema"),
    ("仿真", "模擬", "Simulation", "シミュレーション", "시뮬레이션", "Simulation", "Simulation", "Simulación"),
    ("已切换到原理图视图", "已切換至原理圖檢視", "Switched to Schematic view", "回路図ビューに切り替えました", "회로도 보기로 전환됨", "Zur Schaltplanansicht gewechselt", "Passé en vue Schéma", "Cambiado a vista de Esquema"),
    ("已切换到仿真视图", "已切換至模擬檢視", "Switched to Simulation view", "シミュレーションビューに切り替えました", "시뮬레이션 보기로 전환됨", "Zur Simulationsansicht gewechselt", "Passé en vue Simulation", "Cambiado a vista de Simulación"),
    ("主工具栏", "主工具列", "Main Toolbar", "メインツールバー", "기본 도구 모음", "Hauptsymbolleiste", "Barre d'outils", "Barra principal"),
    ("减少动态", "減少動態", "Reduced", "動きを減らす", "동작 줄이기", "Reduziert", "Réduit", "Reducido"),
    ("标准动画", "標準動畫", "Standard", "標準アニメ", "표준 애니메이션", "Standard", "Standard", "Estándar"),
    ("减少动态效果", "減少動態效果", "Reduce Motion", "視差効果を減らす", "동작 줄이기", "Bewegung reduzieren", "Réduire animations", "Reducir movimiento"),
    ("减少动态效果 ✓", "減少動態效果 ✓", "Reduce Motion ✓", "視差効果を減らす ✓", "동작 줄이기 ✓", "Bewegung reduzieren ✓", "Réduire animations ✓", "Reducir movimiento ✓"),
    ("增强焦点高亮", "增強焦點高亮", "Enhanced Focus Ring", "フォーカス強調", "포커스 강조", "Fokusrahmen stärken", "Contour de focus", "Resaltar enfoque"),
    ("增强焦点高亮 ✓", "增強焦點高亮 ✓", "Enhanced Focus Ring ✓", "フォーカス強調 ✓", "포커스 강조 ✓", "Fokusrahmen stärken ✓", "Contour de focus ✓", "Resaltar enfoque ✓"),
    ("已开启减少动态效果", "已開啟減少動態效果", "Reduced motion enabled", "視差効果の軽減をオンにしました", "동작 줄이기 활성화됨", "Reduzierte Bewegung aktiviert", "Animations réduites activées", "Movimiento reducido activado"),
    ("已恢复平滑过渡动画", "已恢復平滑過渡動畫", "Smooth animations enabled", "スムーズアニメーションを復元しました", "부드러운 애니메이션 복원됨", "Sanfte Animationen aktiviert", "Animations fluides activées", "Animaciones suaves activadas"),
    ("已开启增强焦点高亮", "已開啟增強焦點高亮", "Enhanced focus ring enabled", "フォーカス強調をオンにしました", "포커스 강조 활성화됨", "Fokusrahmen aktiviert", "Contour de focus activé", "Resaltado de enfoque activado"),
    ("已关闭增强焦点高亮", "已關閉增強焦點高亮", "Enhanced focus ring disabled", "フォーカス強調をオフにしました", "포커스 강조 비활성화됨", "Fokusrahmen deaktiviert", "Contour de focus désactivé", "Resaltado de enfoque desactivado"),
    ("自动重编号", "自動重編號", "Annotate Schematic", "自動アノテーション", "자동 번호 지정", "Bauteile annotieren", "Annoter le schéma", "Anotar esquema"),
    ("不连接标记 ×", "不連接標記 ×", "No-Connect ×", "未接続マーク ×", "미연결 표시 ×", "Nicht-Verbunden ×", "Non-connecté ×", "Sin conexión ×"),
    ("工程图框", "工程圖框", "Title Block", "図面枠・表題欄", "도면 테두리", "Zeichnungsrahmen", "Cartouche", "Cajetín"),
    ("工程图框 ✓", "工程圖框 ✓", "Title Block ✓", "図面枠・表題欄 ✓", "도면 테두리 ✓", "Zeichnungsrahmen ✓", "Cartouche ✓", "Cajetín ✓"),
    ("整网高亮查线", "整網高亮查線", "Highlight Net Focus", "ネット強調表示", "네트 강조 추적", "Netz hervorheben", "Surligner réseau", "Resaltar red"),
    ("整网高亮查线 ✓", "整網高亮查線 ✓", "Highlight Net Focus ✓", "ネット強調表示 ✓", "네트 강조 추적 ✓", "Netz hervorheben ✓", "Surligner réseau ✓", "Resaltar red ✓"),
    ("录制剧本", "錄製劇本", "Record Scenario", "シナリオ記録", "시나리오 녹화", "Szenario aufzeichnen", "Enregistrer scénario", "Grabar escenario"),
    ("停止录制", "停止錄製", "Stop Rec", "記録停止", "녹화 중지", "Aufnahme stoppen", "Arrêter enreg.", "Detener grab."),
    ("回放剧本", "回放劇本", "Replay", "再生", "재생", "Abspielen", "Rejouer", "Reproducir"),
    ("重跑新固件", "重跑新韌體", "Rerun Updated FW", "新FW再実行", "새 펌웨어 재실행", "Neue FW starten", "Relancer FW", "Reejecutar FW"),
    ("请将光标移到引脚上再按 Q 放置不连接标记", "請將游標移至腳位再按 Q 放置不連接標記", "Hover a pin and press Q to toggle No-Connect", "ピン上で Q を押して未接続マークを切替", "핀 위에서 Q를 눌러 미연결 표시 전환", "Über Pin fahren und Q für NC drücken", "Survolez une broche et appuyez sur Q", "Pase sobre un pin y pulse Q"),
    ("已标记不连接 ×", "已標記不連接 ×", "Marked No-Connect ×", "未接続マーク設定", "미연결 × 표시됨", "Nicht-Verbunden × gesetzt", "Marqué Non-connecté ×", "Marcado Sin conexión ×"),
    ("已移除不连接 ×", "已移除不連接 ×", "Removed No-Connect ×", "未接続マーク解除", "미연결 × 제거됨", "Nicht-Verbunden × entfernt", "Retiré Non-connecté ×", "Eliminado Sin conexión ×"),
    ("已开启整网高亮查线", "已開啟整網高亮查線", "Net highlight focus enabled", "ネット強調表示をオン", "네트 강조 추적 켜짐", "Netz-Hervorhebung aktiv", "Surlignage réseau activé", "Resaltado de red activado"),
    ("已关闭整网高亮查线", "已關閉整網高亮查線", "Net highlight focus disabled", "ネット強調表示をオフ", "네트 강조 추적 꺼짐", "Netz-Hervorhebung aus", "Surlignage réseau désactivé", "Resaltado de red desactivado"),
    ("已显示标准工程图框与标题栏", "已顯示標準工程圖框與標題欄", "Engineering title block shown", "図面枠と表題欄を表示", "도면 테두리 표시됨", "Zeichnungsrahmen eingeblendet", "Cartouche affiché", "Cajetín mostrado"),
    ("已隐藏工程图框", "已隱藏工程圖框", "Engineering title block hidden", "図面枠を非表示", "도면 테두리 숨김", "Zeichnungsrahmen ausgeblendet", "Cartouche masqué", "Cajetín ocultado"),
    ("已完成原理图自动重编号", "已完成原理圖自動重編號", "Schematic annotated", "自動アノテーション完了", "회로도 자동 번호 지정 완료", "Schaltplan annotiert", "Schéma annoté", "Esquema anotado"),
    ("检测到外部固件更新：", "偵測到外部韌體更新：", "External firmware updated:", "外部FW更新を検出:", "외부 펌웨어 업데이트 감지:", "Externe Firmware aktualisiert:", "Firmware mis à jour :", "Firmware actualizado:"),
    ("开始录制仿真交互剧本", "開始錄製模擬互動劇本", "Recording simulation scenario", "シミュレーションシナリオ記録開始", "시뮬레이션 시나리오 녹화 시작", "Szenario-Aufnahme gestartet", "Enregistrement du scénario", "Grabando escenario"),
    ("已停止录制剧本", "已停止錄製劇本", "Stopped scenario recording", "シナリオ記録を停止", "시나리오 녹화 중지됨", "Szenario-Aufnahme gestoppt", "Enregistrement arrêté", "Grabación detenida"),
    ("暂无可回放的仿真剧本", "暫無可回放的模擬劇本", "No recorded scenario to replay", "再生可能なシナリオがありません", "재생할 시나리오가 없습니다", "Kein Szenario zum Abspielen", "Aucun scénario à rejouer", "Sin escenario para reproducir"),
    ("正在回放仿真剧本", "正在回放模擬劇本", "Replaying simulation scenario", "シナリオを再生中", "시나리오 재생 중", "Szenario wird abgespielt", "Lecture du scénario", "Reproduciendo escenario"),
    ("封装", "封裝", "Footprint", "フットプリント", "풋프린트", "Footprint", "Empreinte", "Huella"),
    ("料号 (LCSC)", "料號 (LCSC)", "Part # (LCSC)", "部品番号 (LCSC)", "부품 번호 (LCSC)", "Teilenr. (LCSC)", "Réf. (LCSC)", "Ref. (LCSC)"),
    ("保存剧本", "儲存劇本", "Save Scenario", "シナリオ保存", "시나리오 저장", "Szenario speichern", "Sauver scénario", "Guardar escenario"),
    ("已保存仿真剧本", "已儲存模擬劇本", "Saved simulation scenario", "シナリオを保存しました", "시뮬레이션 시나리오 저장됨", "Szenario gespeichert", "Scénario enregistré", "Escenario guardado"),
    ("保存剧本失败", "儲存劇本失敗", "Failed to save scenario", "シナリオ保存失敗", "시나리오 저장 실패", "Szenario speichern fehlgeschlagen", "Échec sauvegarde scénario", "Error al guardar escenario"),
    ("序列化剧本失败", "序列化劇本失敗", "Failed to serialize scenario", "シナリオ直列化失敗", "시나리오 직렬화 실패", "Serialisierung fehlgeschlagen", "Échec sérialisation", "Error de serialización"),
    ("加载剧本", "載入劇本", "Load Scenario", "シナリオ読込", "시나리오 불러오기", "Szenario laden", "Charger scénario", "Cargar escenario"),
    ("导出 CSV", "匯出 CSV", "Export CSV", "CSV出力", "CSV 내보내기", "CSV exportieren", "Exporter CSV", "Exportar CSV"),
    ("已导出波形 CSV", "已匯出波形 CSV", "Exported waveform CSV", "波形CSVを出力", "파형 CSV 내보냄", "Wellenform-CSV exportiert", "CSV d'onde exporté", "CSV de onda exportado"),
    ("标 ×", "標 ×", "Mark ×", "×マーク", "× 표시", "× markieren", "Marquer ×", "Marcar ×"),
    ("PCB", "PCB", "PCB", "PCB", "PCB", "PCB", "PCB", "PCB"),
    ("3D", "3D", "3D", "3D", "3D", "3D", "3D", "3D"),
    ("已切换到 PCB 视图", "已切換到 PCB 視圖", "Switched to PCB View", "PCBビューに切替", "PCB 보기로 전환됨", "Zur PCB-Ansicht gewechselt", "Basculé vers la vue PCB", "Cambiado a vista PCB"),
    ("已切换到 3D 视图", "已切換到 3D 視圖", "Switched to 3D View", "3Dビューに切替", "3D 보기로 전환됨", "Zur 3D-Ansicht gewechselt", "Basculé vers la vue 3D", "Cambiado a vista 3D"),
    ("同步原理图", "同步原理圖", "Sync Schematic", "回路図同期", "회로도 동기화", "Schaltplan synchronisieren", "Synchro schéma", "Sincronizar esquema"),
    ("自动布线", "自動佈線", "Autoroute", "自動配線", "자동 배선", "Autorouter", "Routage auto", "Autorruteo"),
    ("清除走线", "清除走線", "Clear Tracks", "配線クリア", "배선 지우기", "Leiterbahnen löschen", "Effacer pistes", "Borrar pistas"),
    ("PCB DRC", "PCB DRC", "PCB DRC", "PCB DRC", "PCB DRC", "PCB DRC", "PCB DRC", "PCB DRC"),
    ("导出 Gerber/CPL", "匯出 Gerber/CPL", "Export Gerber/CPL", "Gerber/CPL出力", "Gerber/CPL 내보내기", "Gerber/CPL exportieren", "Exporter Gerber/CPL", "Exportar Gerber/CPL"),
    ("绿油", "綠油", "Green", "緑", "초록", "Grün", "Vert", "Verde"),
    ("黑油", "黑油", "Black", "黒", "검정", "Schwarz", "Noir", "Negro"),
    ("蓝油", "藍油", "Blue", "青", "파랑", "Blau", "Bleu", "Azul"),
    ("红油", "紅油", "Red", "赤", "빨강", "Rot", "Rouge", "Rojo"),
    ("等轴测", "等軸測", "Isometric", "等角投影", "등각 뷰", "Isometrisch", "Isométrique", "Isométrica"),
    ("俯视", "俯視", "Top View", "上面図", "평면도", "Draufsicht", "Vue de dessus", "Vista superior"),
    ("已同步原理图到 PCB", "已同步原理圖到 PCB", "Synced schematic to PCB", "回路図をPCBに同期しました", "회로도를 PCB에 동기화했습니다", "Schaltplan mit PCB synchronisiert", "Schéma synchronisé vers PCB", "Esquema sincronizado a PCB"),
    ("飞线", "飛線", "Ratsnest", "ラッツネスト", "래츠네스트", "Luftlinien", "Chevelu", "Ratsnest"),
    ("已布通", "已佈通", "Routed", "配線済", "배선됨", "Geroutet", "Routé", "Ruteado"),
    ("过孔", "過孔", "Vias", "ビア", "비아", "Vias", "Vias", "Vías"),
    ("自动布线完成", "自動佈線完成", "Autoroute complete", "自動配線完了", "자동 배선 완료", "Autorouting abgeschlossen", "Routage auto terminé", "Autorruteo completado"),
    ("已清除全部 PCB 走线", "已清除全部 PCB 走線", "Cleared all PCB tracks", "すべてのPCB配線をクリア", "모든 PCB 배선 지움", "Alle PCB-Leiterbahnen gelöscht", "Toutes les pistes effacées", "Todas las pistas borradas"),
    ("PCB DRC 通过（0 错误）", "PCB DRC 通過（0 錯誤）", "PCB DRC passed (0 errors)", "PCB DRC 合格 (0 エラー)", "PCB DRC 통과 (오류 0건)", "PCB DRC bestanden (0 Fehler)", "PCB DRC réussi (0 erreur)", "PCB DRC aprobado (0 errores)"),
    ("PCB DRC 发现问题", "PCB DRC 發現問題", "PCB DRC issues found", "PCB DRC 問題検出", "PCB DRC 문제 발견", "PCB DRC-Probleme gefunden", "Problèmes PCB DRC détectés", "Problemas PCB DRC detectados"),
    ("导出制造文件失败", "匯出製造檔案失敗", "Failed to export manufacturing files", "製造ファイル出力失敗", "제조 파일 내보내기 실패", "Fertigungsdateien-Export fehlgeschlagen", "Échec export fabrication", "Error al exportar fabricación"),
    ("已导出 Gerber/钻孔/CPL/3D 到", "已匯出 Gerber/鑽孔/CPL/3D 到", "Exported Gerber/Drill/CPL/3D to", "Gerber/ドリル/CPL/3Dを出力:", "Gerber/드릴/CPL/3D 내보냄:", "Gerber/Drill/CPL/3D exportiert nach", "Gerber/Perçage/CPL/3D exportés vers", "Gerber/Taladro/CPL/3D exportados a"),
    ("器件", "器件", "Parts", "部品", "부품", "Bauteile", "Composants", "Piezas"),
    ("左键拖拽旋转 · 滚轮缩放", "左鍵拖曳旋轉 · 滾輪縮放", "Drag to orbit · Scroll to zoom", "ドラッグで回転・ホイールで拡大縮小", "드래그 회전 · 스크롤 확대/축소", "Ziehen zum Drehen · Scrollen zum Zoomen", "Glisser pour pivoter · Molette pour zoomer", "Arrastrar para girar · Rueda para zoom"),
    ("正面", "正面", "Top Side", "表面", "윗면", "Oberseite", "Face dessus", "Cara superior"),
    ("背面", "背面", "Bottom Side", "裏面", "아랫면", "Unterseite", "Face dessous", "Cara inferior"),
    ("侧面", "側面", "Side View", "側面図", "측면도", "Seitenansicht", "Vue de côté", "Vista lateral"),
    ("翻面", "翻面", "Flip", "裏返す", "뒤집기", "Wenden", "Retourner", "Voltear"),
    ("封装变体", "封裝變體", "Footprint Variants", "フットプリント変種", "풋프린트 변형", "Footprint-Varianten", "Variantes empreinte", "Variantes de huella"),
    ("板卡与叠层", "板卡與疊層", "Board & Stackup", "基板と積層", "보드 및 적층", "Platine & Lagenaufbau", "Carte & Empilement", "Placa y capas"),
    ("板厚 (mm)", "板厚 (mm)", "Thickness (mm)", "板厚 (mm)", "두께 (mm)", "Dicke (mm)", "Épaisseur (mm)", "Grosor (mm)"),
    ("铜层叠层", "銅層疊層", "Copper Layers", "銅層構成", "동박 층수", "Kupferlagen", "Couches cuivre", "Capas de cobre"),
    ("2 层板", "2 層板", "2-Layer", "2層基板", "2층", "2-Lagig", "2 couches", "2 capas"),
    ("4 层板", "4 層板", "4-Layer", "4層基板", "4층", "4-Lagig", "4 couches", "4 capas"),
    ("6 层板", "6 層板", "6-Layer", "6層基板", "6층", "6-Lagig", "6 couches", "6 capas"),
    ("基板材质", "基板材質", "Substrate Material", "基板材質", "기판 재질", "Substratmaterial", "Matériau substrat", "Material sustrato"),
    ("铝基板", "鋁基板", "Aluminum", "アルミ基板", "알루미늄", "Aluminium", "Aluminium", "Aluminio"),
    ("罗杰斯", "羅傑斯", "Rogers", "ロジャース", "로저스", "Rogers", "Rogers", "Rogers"),
    ("柔性板", "柔性板", "Flex PI", "フレキ基板", "연성 PI", "Flex PI", "Flex PI", "Flex PI"),
    ("表面处理", "表面處理", "Surface Finish", "表面処理", "표면 처리", "Oberfläche", "Finition surface", "Acabado superficial"),
    ("沉金 ENIG", "沉金 ENIG", "ENIG Gold", "無電解金 ENIG", "무전해 금 ENIG", "ENIG Gold", "Or ENIG", "Oro ENIG"),
    ("喷锡 HASL", "噴錫 HASL", "HASL Silver", "はんだレベラー HASL", "HASL 주석", "HASL Zinn", "Étain HASL", "Estaño HASL"),
    ("设计规则", "設計規則", "Design Rules", "設計ルール", "설계 규칙", "Designregeln", "Règles conception", "Reglas de diseño"),
    ("线宽 (mm)", "線寬 (mm)", "Track Width (mm)", "配線幅 (mm)", "배선 폭 (mm)", "Leiterbahnbreite (mm)", "Largeur piste (mm)", "Ancho pista (mm)"),
    ("电源线宽", "電源線寬", "Power Width", "電源配線幅", "전원 배선 폭", "Power-Breite", "Largeur alim", "Ancho energía"),
    ("安全间距", "安全間距", "Clearance", "クリアランス", "클리어런스", "Abstand", "Espacement", "Separación"),
    ("图层显隐", "圖層顯隱", "Layer Visibility", "レイヤー表示", "레이어 표시", "Ebenensichtbarkeit", "Visibilité couches", "Visibilidad capas"),
    ("丝印", "絲印", "Silkscreen", "シルク", "실크", "Bestückungsdruck", "Sérigraphie", "Serigrafía"),
    ("模块", "模組", "Module", "モジュール", "모듈", "Modul", "Module", "Módulo"),
    ("模块框", "模組框", "Module Boxes", "モジュール枠", "모듈 박스", "Modulrahmen", "Cadres module", "Marcos módulo"),
    ("添加模块框", "新增模組框", "Add Module Box", "モジュール枠追加", "모듈 박스 추가", "Modulrahmen hinzufügen", "Ajouter cadre module", "Añadir marco módulo"),
    ("已添加模块框", "已新增模組框", "Added module box", "モジュール枠を追加しました", "모듈 박스를 추가했습니다", "Modulrahmen hinzugefügt", "Cadre module ajouté", "Marco módulo añadido"),
    ("功能分区描述", "功能分區描述", "Functional block description", "機能ブロック説明", "기능 블록 설명", "Funktionsblock-Beschreibung", "Description du bloc fonctionnel", "Descripción del bloque funcional"),
    ("主图", "主圖", "Main Sheet", "メインシート", "메인 시트", "Hauptblatt", "Feuille principale", "Hoja principal"),
    ("图纸页", "圖紙頁", "Sheet", "シート", "시트", "Blatt", "Feuille", "Hoja"),
    ("新增页", "新增頁", "New Page", "新規ページ", "새 페이지", "Neue Seite", "Nouvelle page", "Nueva página"),
    ("已新增原理图页", "已新增原理圖頁", "Added schematic page", "回路図ページを追加しました", "회로도 페이지를 추가했습니다", "Schaltplanseite hinzugefügt", "Page de schéma ajoutée", "Página de esquema añadida"),
    ("图幅", "圖幅", "Paper Size", "用紙サイズ", "용지 크기", "Blattgröße", "Format papier", "Tamaño papel"),
    ("自动排布与分页预设", "自動排佈與分頁預設", "Auto-Layout & Pagination", "自動配置・ページ分割", "자동 배치 및 페이지 분할", "Auto-Layout & Seitenaufteilung", "Mise en page & pagination", "Auto-diseño y paginación"),
    ("单页共边网格", "單頁共邊網格", "Single-Sheet Grid", "単一シート格子", "단일 시트 그리드", "Einzelblatt-Raster", "Grille feuille unique", "Cuadrícula hoja única"),
    ("按功能域分页", "按功能域分頁", "Split by Function", "機能別ページ分割", "기능별 페이지 분할", "Nach Funktion aufteilen", "Diviser par fonction", "Dividir por función"),
    ("按容量分页(≤10)", "按容量分頁(≤10)", "Split by Count (≤10)", "部品数分割 (≤10)", "부품 수 분할 (≤10)", "Nach Anzahl (≤10)", "Diviser par nb (≤10)", "Dividir por cant (≤10)"),
    ("已完成学术化模块排布与分页", "已完成學術化模組排佈與分頁", "Applied academic module layout & pagination", "学術モジュール配置とページ分割を適用", "학술 모듈 배치 및 페이지 분할 완료", "Akademisches Modul-Layout angewendet", "Mise en page modulaire appliquée", "Diseño modular académico aplicado"),
    ("页", "頁", "pages", "ページ", "페이지", "Seiten", "pages", "páginas"),
    ("内电层铺铜", "內電層鋪銅", "Inner Power Planes", "内層プレーン", "내부 전원 플레인", "Innenlagen-Flächen", "Plans d'alimentation", "Planos internos"),
    ("信号层", "信號層", "Signal", "信号層", "신호층", "Signal", "Signal", "Señal"),
    ("已加载仿真剧本", "已載入模擬劇本", "Loaded simulation scenario", "シナリオを読み込みました", "시나리오를 불러왔습니다", "Szenario geladen", "Scénario chargé", "Escenario cargado"),
    ("加载剧本失败", "載入劇本失敗", "Failed to load scenario", "シナリオ読込失敗", "시나리오 불러오기 실패", "Szenario laden fehlgeschlagen", "Échec chargement scénario", "Error al cargar escenario"),
    ("L1 编译模型", "L1 編譯模型", "L1 Behavior VM", "L1 挙動VM", "L1 동작 VM", "L1 Verhaltens-VM", "VM Comportement L1", "VM Comportamiento L1"),
    ("L2 WASM 沙箱", "L2 WASM 沙箱", "L2 WASM Sandbox", "L2 WASMサンドボックス", "L2 WASM 샌드박스", "L2 WASM-Sandbox", "Sandbox WASM L2", "Sandbox WASM L2"),
    ("MCU 指令内核", "MCU 指令核心", "MCU ISA Core", "MCU ISAコア", "MCU ISA 코어", "MCU ISA-Kern", "Cœur ISA MCU", "Núcleo ISA MCU"),
    ("模拟基元", "類比基元", "Analog Primitive", "アナログ素子", "아날로그 소자", "Analog-Grundelement", "Élément analogique", "Primitiva analógica"),
    ("收起", "收合", "Collapse", "折りたたむ", "접기", "Einklappen", "Réduire", "Contraer"),
    ("全部", "全部", "All", "すべて", "전체", "Alle", "Tous", "Todos"),
    ("仅错误", "僅錯誤", "Errors only", "エラーのみ", "오류만", "Nur Fehler", "Erreurs seules", "Solo errores"),
    ("仅警告", "僅警告", "Warnings only", "警告のみ", "경고만", "Nur Warnungen", "Avertissements seuls", "Solo advertencias"),
    ("恢复已忽略", "復原已忽略", "Restore ignored", "無視を復元", "무시 항목 복원", "Ignorierte wiederherstellen", "Restaurer ignorés", "Restaurar ignorados"),
    ("双游标", "雙游標", "Dual Cursors", "デュアルカーソル", "이중 커서", "Doppel-Cursor", "Double curseur", "Cursores dobles"),
    ("游标A", "游標A", "Cursor A", "カーソル A", "커서 A", "Cursor A", "Curseur A", "Cursor A"),
    ("游标B", "游標B", "Cursor B", "カーソル B", "커서 B", "Cursor B", "Curseur B", "Cursor B"),
    // ── 左侧器件库 ───────────────────────────────────────────────────
    ("器件库", "元件庫", "Library", "部品ライブラリ", "부품 라이브러리", "Bauteile", "Composants", "Componentes"),
    ("搜索器件…", "搜尋元件…", "Search components...", "部品を検索…", "부품 검색…", "Bauteile suchen…", "Rechercher…", "Buscar piezas…"),
    ("器件", "元件", "Components", "部品", "부품", "Bauteile", "Composants", "Componentes"),
    // ── 属性栏 ───────────────────────────────────────────────────────
    ("属性", "屬性", "Properties", "プロパティ", "속성", "Eigenschaften", "Propriétés", "Propiedades"),
    ("未选中元件", "未選取元件", "No selection", "部品未選択", "선택된 부품 없음", "Kein Bauteil gewählt", "Aucun composant sélectionné", "Sin selección"),
    ("元件", "元件", "Element", "部品", "부품", "Bauteil", "Composant", "Componente"),
    ("原理图编辑器", "原理圖編輯器", "Schematic Editor", "回路図エディタ", "회로도 편집기", "Schaltplan-Editor", "Éditeur de schémas", "Editor de esquemas"),
    ("参数", "參數", "Parameters", "パラメータ", "파라미터", "Parameter", "Paramètres", "Parámetros"),
    ("无问题", "無問題", "No issues", "問題なし", "문제 없음", "Keine Probleme", "Aucun problème", "Sin problemas"),
    ("宽度", "寬度", "Width", "幅", "너비", "Breite", "Largeur", "Ancho"),
    ("高度", "高度", "Height", "高さ", "높이", "Höhe", "Hauteur", "Alto"),
    ("子图", "子圖", "Subsheets", "サブシート", "서브시트", "Unterblätter", "Sous-feuilles", "Subhojas"),
    ("标签", "標籤", "Labels", "ラベル", "라벨", "Labels", "Étiquettes", "Etiquetas"),
    ("总线", "匯流排", "Buses", "バス", "버스", "Busse", "Bus", "Buses"),
    ("已选中", "已選取", "Selected", "選択済み", "선택됨", "Ausgewählt", "Sélectionné", "Seleccionado"),
    ("条连线", "條連線", "nets", "ネット", "네트", "Netze", "réseaux", "redes"),
    ("未选中", "未選取", "Nothing", "未選択", "선택 없음", "Nichts", "Rien", "Nada"),
    ("事件:", "事件:", "event:", "イベント:", "이벤트:", "Ereignis:", "Événement :", "Evento:"),
    ("事件: —", "事件: —", "event: —", "イベント: —", "이벤트: —", "Ereignis: —", "Événement : —", "Evento: —"),
    ("右键网络 → 添加探针，波形显示在这里", "右鍵網路 → 新增探針，波形顯示在這裡", "Right-click a net → add probe; waveform shows here", "ネットを右クリック → プローブ追加でここに波形表示", "네트 우클릭 → 프로브 추가 시 여기에 파형 표시", "Rechtsklick auf Netz → Sonde hinzufügen; Kurve erscheint hier", "Clic droit sur un réseau → ajouter une sonde", "Clic derecho en una red → añadir sonda"),
    ("网", "網路", "Nets", "ネット", "네트", "Netze", "Réseaux", "Redes"),
    ("格式", "格式", "Format", "形式", "형식", "Format", "Format", "Formato"),
    ("场景", "場景", "Sheet", "シート", "시트", "Blatt", "Feuille", "Hoja"),
    ("引脚 / 网", "腳位 / 網路", "Pins / Nets", "ピン / ネット", "핀 / 네트", "Pins / Netze", "Broches / Réseaux", "Pines / Redes"),
    ("电气量（求解快照）", "電氣量（求解快照）", "Electrical values (snapshot)", "電気量（スナップショット）", "전기적 값 (스냅샷)", "Elektrische Werte (Schnappschuss)", "Valeurs électriques (instantané)", "Valores eléctricos (instantánea)"),
    ("电压", "電壓", "Voltage", "電圧", "전압", "Spannung", "Tension", "Voltaje"),
    ("电流", "電流", "Current", "電流", "전류", "Strom", "Courant", "Corriente"),
    ("亮度", "亮度", "Brightness", "輝度", "밝기", "Helligkeit", "Luminosité", "Brillo"),
    // ── 时间轴 ───────────────────────────────────────────────────────
    ("播放", "播放", "Play", "再生", "재생", "Abspielen", "Lire", "Reproducir"),
    ("暂停", "暫停", "Pause", "一時停止", "일시정지", "Pause", "Pause", "Pausa"),
    ("上一步", "上一步", "Prev", "前へ", "이전", "Zurück", "Précédent", "Anterior"),
    ("下一步", "下一步", "Next", "次へ", "다음", "Weiter", "Suivant", "Siguiente"),
    ("样本", "樣本", "Sample", "サンプル", "샘플", "Sample", "Échantillon", "Muestra"),
    ("事件驱动", "事件驅動", "event-driven", "イベント駆動", "이벤트 기반", "ereignisgesteuert", "événementiel", "por eventos"),
    ("窗口", "視窗", "window", "ウィンドウ", "창", "Fenster", "fenêtre", "ventana"),
    // ── 状态栏 ───────────────────────────────────────────────────────
    ("缩放", "縮放", "Zoom", "ズーム", "확대/축소", "Zoom", "Zoom", "Zoom"),
    ("网格", "網格", "Grid", "グリッド", "그리드", "Raster", "Grille", "Cuadrícula"),
    ("选中", "選取", "Selected", "選択", "선택", "Ausgewählt", "Sélectionné", "Seleccionado"),
    ("无快照", "無快照", "no snapshot", "スナップショットなし", "스냅샷 없음", "kein Schnappschuss", "aucun instantané", "sin instantánea"),
    ("组件包", "元件包", "Packages", "パッケージ", "패키지", "Pakete", "Paquets", "Paquetes"),
    ("场景已加载", "場景已載入", "scene loaded", "シート読込済み", "시트 로드됨", "Blatt geladen", "feuille chargée", "hoja cargada"),
    ("个连线", "條連線", "nets", "ネット", "네트", "Netze", "réseaux", "redes"),
    ("外置 trace", "外部 trace", "external trace", "外部トレース", "외부 트레이스", "externer Trace", "trace externe", "traza externa"),
    ("无 circuit-trace", "無 circuit-trace", "no circuit-trace", "circuit-trace なし", "circuit-trace 없음", "kein circuit-trace", "aucune circuit-trace", "sin circuit-trace"),
    // ── 视图 / 设置菜单 ──────────────────────────────────────────────
    ("主题", "主題", "Theme", "テーマ", "테마", "Design", "Thème", "Tema"),
    ("设置", "設定", "Settings", "設定", "설정", "Einstellungen", "Paramètres", "Ajustes"),
    ("设置…", "設定…", "Settings…", "設定…", "설정…", "Einstellungen…", "Paramètres…", "Ajustes…"),
    ("设置自动保存到用户配置目录", "設定自動儲存至使用者設定目錄", "Settings are saved to your user config directory", "設定は自動的に保存されます", "설정은 자동으로 저장됩니다", "Einstellungen werden automatisch gespeichert", "Enregistré automatiquement", "Guardado automáticamente"),
    ("深色（Zed）", "深色（Zed）", "Dark (Zed)", "ダーク (Zed)", "다크 (Zed)", "Dunkel (Zed)", "Sombre (Zed)", "Oscuro (Zed)"),
    ("浅色", "淺色", "Light", "ライト", "라이트", "Hell", "Clair", "Claro"),
    ("高对比", "高對比", "High contrast", "ハイコントラスト", "고대비", "Hoher Kontrast", "Contraste élevé", "Alto contraste"),
    ("深色", "深色", "Dark", "ダーク", "다크", "Dunkel", "Sombre", "Oscuro"),
    ("波形面板 ✓", "波形面板 ✓", "Waveforms ✓", "波形パネル ✓", "파형 패널 ✓", "Wellenform-Panel ✓", "Panneau d'ondes ✓", "Panel de ondas ✓"),
    ("波形面板", "波形面板", "Waveforms", "波形パネル", "파형 패널", "Wellenform-Panel", "Panneau d'ondes", "Panel de ondas"),
    ("空格 + 拖", "空白鍵 + 拖曳", "Space + drag", "Space + ドラッグ", "Space + 드래그", "Leertaste + Ziehen", "Espace + glisser", "Espacio + arrastrar"),
    ("中键拖", "中鍵拖曳", "Middle-drag", "中ドラッグ", "가운데 드래그", "Mittelklick-Ziehen", "Clic milieu + glisser", "Botón central + arrastrar"),
    ("滚轮", "滾輪", "Wheel", "ホイール", "휠", "Mausrad", "Molette", "Rueda"),
    ("方向键", "方向鍵", "Arrow keys", "矢印キー", "방향키", "Pfeiltasten", "Flèches", "Teclas de flecha"),
    ("语言", "語言", "Language", "言語", "언어", "Sprache", "Langue", "Idioma"),
    ("字号", "字級", "Text size", "文字サイズ", "글꼴 크기", "Schriftgröße", "Taille police", "Tamaño fuente"),
    ("小", "小", "Small", "小", "작게", "Klein", "Petit", "Pequeño"),
    ("标准", "標準", "Default", "標準", "보통", "Normal", "Normal", "Normal"),
    ("大", "大", "Large", "大", "크게", "Groß", "Grand", "Grande"),
    ("无障碍", "無障礙", "Accessibility", "アクセシビリティ", "접근성", "Barrierefreiheit", "Accessibilité", "Accesibilidad"),
    ("中文", "繁體中文", "Chinese", "中国語", "중국어", "Chinesisch", "Chinois", "Chino"),
    // ── 帮助 / 右键菜单 ──────────────────────────────────────────────
    ("快捷键", "快速鍵", "Shortcuts", "ショートカット", "단축키", "Tastenkürzel", "Raccourcis", "Atajos"),
    ("快捷键帮助", "快速鍵說明", "Keyboard shortcuts", "キーボードショートカット", "키보드 단축키", "Tastaturkürzel", "Raccourcis clavier", "Atajos de teclado"),
    ("重命名连线", "重新命名連線", "Rename net", "ネット名変更", "네트 이름 바꾸기", "Netz umbenennen", "Renommer le réseau", "Renombrar red"),
    ("自动布线（A*）", "自動佈線（A*）", "Auto-route (A*)", "自動配線 (A*)", "자동 배선 (A*)", "Auto-Routing (A*)", "Routage auto (A*)", "Autorruteo (A*)"),
    ("复制", "複製", "Duplicate", "複製", "복제", "Duplizieren", "Dupliquer", "Duplicar"),
    ("全选", "全選", "Select all", "すべて選択", "모두 선택", "Alle auswählen", "Tout sélectionner", "Seleccionar todo"),
    ("删除元件", "刪除元件", "Delete element", "部品を削除", "부품 삭제", "Bauteil löschen", "Supprimer le composant", "Eliminar componente"),
    ("删除连线", "刪除連線", "Delete wire", "配線を削除", "배선 삭제", "Leitung löschen", "Supprimer le fil", "Eliminar cable"),
    ("删除此段连线", "刪除此段連線", "Delete segment", "この線分を削除", "이 세그먼트 삭제", "Segment löschen", "Supprimer ce segment", "Eliminar segmento"),
    ("删除整条连线", "刪除整條連線", "Delete entire net", "ネット全体を削除", "전체 네트 삭제", "Gesamtes Netz löschen", "Supprimer tout le réseau", "Eliminar toda la red"),
    ("取消", "取消", "Cancel", "キャンセル", "취소", "Abbrechen", "Annuler", "Cancelar"),
    ("确定", "確定", "OK", "OK", "확인", "OK", "OK", "Aceptar"),
    ("重命名", "重新命名", "Rename", "名前変更", "이름 바꾸기", "Umbenennen", "Renommer", "Renombrar"),
    ("当前", "目前", "current", "現在", "현재", "aktuell", "actuel", "actual"),
    // ── 快捷键面板 ───────────────────────────────────────────────────
    ("工具", "工具", "Tools", "ツール", "도구", "Werkzeuge", "Outils", "Herramientas"),
    ("选择工具", "選取工具", "Select tool", "選択ツール", "선택 도구", "Auswahlwerkzeug", "Outil sélection", "Herramienta selección"),
    ("放置工具（点画布放器件）", "放置工具（點畫布放元件）", "Place tool (click canvas)", "配置ツール（キャンバスをクリック）", "배치 도구 (캔버스 클릭)", "Platzierwerkzeug (Klick auf Fläche)", "Outil placement (clic sur canevas)", "Herramienta colocar (clic en lienzo)"),
    ("连线工具（点/拖引脚）", "連線工具（點/拖腳位）", "Wire tool (click/drag pins)", "配線ツール（ピンをクリック/ドラッグ）", "배선 도구 (핀 클릭/드래그)", "Verdrahtung (Pins klicken/ziehen)", "Outil câblage (cliquer/glisser broches)", "Herramienta cablear (clic/arrastrar pines)"),
    ("临时平移", "暫時平移", "Temporary pan", "一時移動", "임시 이동", "Temporäres Verschieben", "Déplacement temporaire", "Desplazamiento temporal"),
    ("平移画布", "平移畫布", "Pan canvas", "キャンバス移動", "캔버스 이동", "Fläche verschieben", "Déplacer le canevas", "Mover lienzo"),
    ("以光标为中心缩放", "以游標為中心縮放", "Zoom at cursor", "カーソル位置で拡大縮小", "커서 위치 확대/축소", "Am Cursor zoomen", "Zoomer au curseur", "Zoom en el cursor"),
    ("放大", "放大", "Zoom in", "拡大", "확대", "Vergrößern", "Zoom avant", "Acercar"),
    ("缩小", "縮小", "Zoom out", "縮小", "축소", "Verkleinern", "Zoom arrière", "Alejar"),
    ("缩放 100%", "縮放 100%", "Zoom 100%", "100% 表示", "100% 배율", "Zoom 100%", "Zoom 100%", "Zoom 100%"),
    ("保存场景", "儲存場景", "Save scene", "シートを保存", "시트 저장", "Blatt speichern", "Enregistrer la feuille", "Guardar hoja"),
    ("导出网表 znet/1", "匯出網表 znet/1", "Export znet/1", "znet/1 ネットリスト出力", "znet/1 내보내기", "znet/1 exportieren", "Exporter znet/1", "Exportar znet/1"),
    ("复制选中元件", "複製選取元件", "Duplicate selection", "選択部品を複製", "선택 부품 복제", "Auswahl duplizieren", "Dupliquer la sélection", "Duplicar selección"),
    ("删除选中元件/连线", "刪除選取元件/連線", "Delete selection/net", "選択部品/ネットを削除", "선택 부품/네트 삭제", "Auswahl/Netz löschen", "Supprimer sélection/réseau", "Eliminar selección/red"),
    ("旋转 90°", "旋轉 90°", "Rotate 90°", "90° 回転", "90° 회전", "90° drehen", "Pivoter de 90°", "Rotar 90°"),
    ("微调 1 格（Shift ×5）", "微調 1 格（Shift ×5）", "Nudge 1 grid (Shift ×5)", "1グリッド移動 (Shift ×5)", "1그리드 이동 (Shift ×5)", "Um 1 Raster verschieben (Shift ×5)", "Décaler 1 grille (Shift ×5)", "Mover 1 cuadrícula (Shift ×5)"),
    ("取消选择/取消连线", "取消選取/取消連線", "Cancel selection/wire", "選択/配線を解除", "선택/배선 취소", "Auswahl/Leitung abbrechen", "Annuler sélection/câblage", "Cancelar selección/cable"),
    ("显示/隐藏快捷键帮助", "顯示/隱藏快速鍵說明", "Toggle shortcut help", "ショートカット表示切替", "단축키 도움말 전환", "Tastenkürzel umschalten", "Afficher/masquer l'aide", "Mostrar/ocultar atajos"),
    ("显示网格 ✓", "顯示網格 ✓", "Show grid ✓", "グリッド表示 ✓", "그리드 표시 ✓", "Raster anzeigen ✓", "Afficher la grille ✓", "Mostrar cuadrícula ✓"),
    ("显示网格", "顯示網格", "Show grid", "グリッド表示", "그리드 표시", "Raster anzeigen", "Afficher la grille", "Mostrar cuadrícula"),
    ("隐藏网格", "隱藏網格", "Hide grid", "グリッド非表示", "그리드 숨기기", "Raster ausblenden", "Masquer la grille", "Ocultar cuadrícula"),
    // ── 其它界面文案 ─────────────────────────────────────────────────
    ("重命名连线 · 当前", "重新命名連線 · 目前", "Rename net · current", "ネット名変更 · 現在", "네트 이름 바꾸기 · 현재", "Netz umbenennen · aktuell", "Renommer réseau · actuel", "Renombrar red · actual"),
    ("重命名连线：输入新网名，回车确认", "重新命名連線：輸入新網名，Enter 確認", "Renaming net: type a name, Enter to confirm", "ネット名変更: 名前を入力し Enter で確定", "네트 이름 바꾸기: 새 이름 입력 후 Enter", "Netz umbenennen: Name eingeben, Enter bestätigen", "Renommer le réseau : saisir puis Entrée", "Renombrar red: escribir nombre y Enter"),
    ("回车确认 · Esc 取消 · 重名会被拒绝", "Enter 確認 · Esc 取消 · 重名會被拒絕", "Enter to confirm · Esc to cancel · duplicate names rejected", "Enter で確定 · Esc で取消 · 重複名は不可", "Enter 확인 · Esc 취소 · 중복 이름 거부", "Enter bestätigen · Esc abbrechen · Duplikate abgelehnt", "Entrée confirmer · Échap annuler · doublons refusés", "Enter confirmar · Esc cancelar · duplicados rechazados"),
    ("项", "項", "items", "件", "항목", "Einträge", "éléments", "elementos"),
    ("电源", "電源", "Power", "電源", "전원", "Strom", "Alim.", "Alim."),
    ("地", "地", "GND", "GND", "접지", "Masse", "Masse", "Tierra"),
    ("信号", "訊號", "Signal", "信号", "신호", "Signal", "Signal", "Señal"),
    ("主题已切换", "主題已切換", "Theme changed", "テーマを変更しました", "테마가 변경되었습니다", "Design geändert", "Thème modifié", "Tema cambiado"),
    ("语言已切换", "語言已切換", "Language changed", "言語を変更しました", "언어가 변경되었습니다", "Sprache geändert", "Langue modifiée", "Idioma cambiado"),
    ("P1：多选/框选/撤销/搜索/菜单已接", "P1：多選/框選/復原/搜尋/選單已接", "P1: multi-select / rubber band / undo / search / menus wired", "P1: 複数選択 / 矩形選択 / 元に戻す / 検索 / メニュー対応", "P1: 다중 선택 / 영역 선택 / 실행 취소 / 검색 / 메뉴 연결됨", "P1: Mehrfachauswahl / Rahmen / Rückgängig / Suche / Menüs aktiv", "P1 : multi-sélection / cadre / annuler / recherche / menus actifs", "P1: multiselección / marco / deshacer / búsqueda / menús activos"),
    ("关于 zhul-simulation", "關於 zhul-simulation", "About zhul-simulation", "zhul-simulation について", "zhul-simulation 정보", "Über zhul-simulation", "À propos de zhul-simulation", "Acerca de zhul-simulation"),
    ("点 + 放置 · 拖拽元件 · 滚轮缩放", "點 + 放置 · 拖曳元件 · 滾輪縮放", "Click + to place · drag parts · wheel to zoom", "+ をクリックして配置 · 部品をドラッグ · ホイールで拡大縮小", "+ 클릭하여 배치 · 부품 드래그 · 휠로 확대/축소", "+ klicken zum Platzieren · Bauteile ziehen · Mausrad zum Zoomen", "Cliquer + pour placer · glisser composants · molette zoom", "Clic en + para colocar · arrastrar piezas · rueda para zoom"),
    ("点击器件可预览原理图 / PCB / 3D", "點擊元件可預覽原理圖 / PCB / 3D", "Click a part to preview Schematic / PCB / 3D", "部品をクリックして回路図 / PCB / 3D をプレビュー", "부품을 클릭하여 회로도 / PCB / 3D 미리보기", "Bauteil klicken für Schaltplan / PCB / 3D-Vorschau", "Cliquer un composant pour aperçu Schéma / PCB / 3D", "Clic en una pieza para ver Esquema / PCB / 3D"),
    ("添加到原理图", "新增至原理圖", "Add to Schematic", "回路図に追加", "회로도에 추가", "Zum Schaltplan hinzufügen", "Ajouter au schéma", "Añadir al esquema"),
    ("自动排版", "自動排版", "Auto-Place", "自動配置", "자동 배치", "Auto-Platzierung", "Placement auto", "Auto-ubicar"),
    ("自动排版完成", "自動排版完成", "Auto-placement done", "自動配置が完了しました", "자동 배치 완료", "Auto-Platzierung abgeschlossen", "Placement automatique terminé", "Auto-ubicación completada"),
    ("跳过 GND (铺铜)", "跳過 GND (鋪銅)", "Skip GND (Pour)", "GND スキップ (ベタ)", "GND 건너뛰기 (동박)", "GND überspringen (Kupferfläche)", "Ignorer GND (plan de masse)", "Omitir GND (plano)"),
    ("指派板载接插件", "指派板載接插件", "Assign Board Connector", "基板コネクタを割当", "보드 커넥터 지정", "Board-Stecker zuweisen", "Assigner connecteur", "Asignar conector"),
    ("单排针", "單排針", "1xN Header", "1列ピンヘッダ", "1열 핀헤더", "1xN Stiftleiste", "Barrette 1xN", "Cabezal 1xN"),
    ("单排母", "單排母", "1xN Socket", "1列ピンソケット", "1열 핀소켓", "1xN Buchsenleiste", "Embase 1xN", "Zócalo 1xN"),
    ("双排针", "雙排針", "2xM Header", "2列ピンヘッダ", "2열 핀헤더", "2xM Stiftleiste", "Barrette 2xM", "Cabezal 2xM"),
    ("FPC 软排线", "FPC 軟排線", "FPC Ribbon", "FPC フレキ", "FPC 커넥터", "FPC-Buchse", "Nappe FPC", "FPC Cinta"),
    ("接线端子", "接線端子", "Screw Term", "端子台", "터미널 블록", "Schraubklemme", "Bornier", "Bornera"),
    ("Esc / 点击关闭", "Esc / 點擊關閉", "Esc / click to close", "Esc / クリックで閉じる", "Esc / 클릭하여 닫기", "Esc / Klicken zum Schließen", "Échap / clic pour fermer", "Esc / clic para cerrar"),
    ("Enter 跳转 · Esc 关闭", "Enter 跳轉 · Esc 關閉", "Enter to jump · Esc to close", "Enter で移動 · Esc で閉じる", "Enter 이동 · Esc 닫기", "Enter springen · Esc schließen", "Entrée aller · Échap fermer", "Enter ir · Esc cerrar"),
    ("无 circuit-trace（zs test --circuit-trace）", "無 circuit-trace（zs test --circuit-trace）", "No circuit-trace (zs test --circuit-trace)", "circuit-trace なし (zs test --circuit-trace)", "circuit-trace 없음 (zs test --circuit-trace)", "Kein circuit-trace (zs test --circuit-trace)", "Pas de circuit-trace (zs test --circuit-trace)", "Sin circuit-trace (zs test --circuit-trace)"),
    ("已取消拖动", "已取消拖曳", "Drag canceled", "ドラッグをキャンセルしました", "드래그가 취소되었습니다", "Ziehen abgebrochen", "Glisser annulé", "Arrastre cancelado"),
    ("已取消拖放", "已取消拖放", "Drop canceled", "ドロップをキャンセルしました", "드롭이 취소되었습니다", "Ablegen abgebrochen", "Dépôt annulé", "Soltar cancelado"),
    ("布线模式：正交", "佈線模式：正交", "Routing: orthogonal", "配線モード: 直交", "배선 모드: 직교", "Routing: orthogonal", "Routage : orthogonal", "Enrutado: ortogonal"),
    ("布线模式：正交 ✓", "佈線模式：正交 ✓", "✓ Routing: orthogonal", "✓ 配線モード: 直交", "✓ 배선 모드: 직교", "✓ Routing: orthogonal", "✓ Routage : orthogonal", "✓ Enrutado: ortogonal"),
    ("布线模式：45°", "佈線模式：45°", "Routing: 45°", "配線モード: 45°", "배선 모드: 45°", "Routing: 45°", "Routage : 45°", "Enrutado: 45°"),
    ("布线模式：45° ✓", "佈線模式：45° ✓", "✓ Routing: 45°", "✓ 配線モード: 45°", "✓ 배선 모드: 45°", "✓ Routing: 45°", "✓ Routage : 45°", "✓ Enrutado: 45°"),
    ("左对齐", "左對齊", "Align left", "左揃え", "왼쪽 정렬", "Linksbündig", "Aligner à gauche", "Alinear a la izquierda"),
    ("水平居中", "水平置中", "Align center horizontally", "水平中央揃え", "가로 가운데 정렬", "Horizontal zentrieren", "Centrer horizontalement", "Centrar horizontalmente"),
    ("右对齐", "右對齊", "Align right", "右揃え", "오른쪽 정렬", "Rechtsbündig", "Aligner à droite", "Alinear a la derecha"),
    ("顶对齐", "頂部對齊", "Align top", "上揃え", "위쪽 정렬", "Oben ausrichten", "Aligner en haut", "Alinear arriba"),
    ("垂直居中", "垂直置中", "Align center vertically", "垂直中央揃え", "세로 가운데 정렬", "Vertikal zentrieren", "Centrer verticalement", "Centrar verticalmente"),
    ("底对齐", "底部對齊", "Align bottom", "下揃え", "아래쪽 정렬", "Unten ausrichten", "Aligner en bas", "Alinear abajo"),
    ("水平等距", "水平等距", "Distribute horizontally", "水平等間隔", "가로 균등 배치", "Horizontal verteilen", "Répartir horizontalement", "Distribuir horizontalmente"),
    ("垂直等距", "垂直等距", "Distribute vertically", "垂直等間隔", "세로 균등 배치", "Vertikal verteilen", "Répartir verticalement", "Distribuir verticalmente"),
    ("水平镜像", "水平鏡像", "Mirror horizontally", "左右反転", "좌우 대칭", "Horizontal spiegeln", "Miroir horizontal", "Reflejar horizontalmente"),
    ("重新加载场景", "重新載入場景", "Reload scene", "シートを再読込", "시트 새로고침", "Blatt neu laden", "Recharger la feuille", "Recargar hoja"),
    ("导出波形 HTML", "匯出波形 HTML", "Export waveform HTML", "波形 HTML を出力", "파형 HTML 내보내기", "Wellenform-HTML exportieren", "Exporter onde HTML", "Exportar onda HTML"),
    ("返回上级图纸", "返回上級圖紙", "Go to parent sheet", "親シートに戻る", "상위 시트로 이동", "Zum übergeordneten Blatt", "Aller à la feuille parente", "Ir a la hoja superior"),
    ("恢复自动保存", "恢復自動儲存", "Restore autosave", "自動保存を復元", "자동 저장 복원", "Autosave wiederherstellen", "Restaurer sauvegarde auto", "Restaurar autoguardado"),
    ("服务", "服務", "Services", "サービス", "서비스", "Dienste", "Services", "Servicios"),
    ("退出 zhul-simulation", "結束 zhul-simulation", "Quit zhul-simulation", "zhul-simulation を終了", "zhul-simulation 종료", "zhul-simulation beenden", "Quitter zhul-simulation", "Salir de zhul-simulation"),
    ("zhul-simulation · GPUI 原理图编辑器 · ZSCH/1", "zhul-simulation · GPUI 原理圖編輯器 · ZSCH/1", "zhul-simulation · GPUI Schematic Editor · ZSCH/1", "zhul-simulation · GPUI 回路図エディタ · ZSCH/1", "zhul-simulation · GPUI 회로도 편집기 · ZSCH/1", "zhul-simulation · GPUI Schaltplan-Editor · ZSCH/1", "zhul-simulation · Éditeur GPUI · ZSCH/1", "zhul-simulation · Editor GPUI · ZSCH/1"),
    ("原理图编辑器 · GPUI Kit 0.11 · ZSCH/1 · 组件包驱动", "原理圖編輯器 · GPUI Kit 0.11 · ZSCH/1 · 元件包驅動", "Schematic Editor · GPUI Kit 0.11 · ZSCH/1 · package-driven", "回路図エディタ · GPUI Kit 0.11 · ZSCH/1 · パッケージ駆動", "회로도 편집기 · GPUI Kit 0.11 · ZSCH/1 · 패키지 기반", "Schaltplan-Editor · GPUI Kit 0.11 · ZSCH/1 · paketbasiert", "Éditeur de schémas · GPUI Kit 0.11 · ZSCH/1 · par paquets", "Editor de esquemas · GPUI Kit 0.11 · ZSCH/1 · basado en paquetes"),
    ("无障碍：高对比主题 + 全键盘操作；屏幕阅读器语义待组件层迁移", "無障礙：高對比主題 + 全鍵盤操作；螢幕閱讀器語義待元件層遷移", "Accessibility: high-contrast theme + full keyboard control; screen-reader semantics pending component-layer migration", "アクセシビリティ: ハイコントラスト + フルキーボード操作", "접근성: 고대비 테마 + 전체 키보드 제어 지원", "Barrierefreiheit: Kontrast-Design + vollständige Tastatursteuerung", "Accessibilité : contraste élevé + contrôle clavier complet", "Accesibilidad: alto contraste + control total por teclado"),
    ("重新加载：P2 接文件对话框", "重新載入：P2 接檔案對話框", "Reload: file dialog pending", "再読込: ファイルダイアログ準備中", "새로고침: 파일 대화상자 준비 중", "Neu laden: Dateidialog ausstehend", "Recharger : dialogue fichier en attente", "Recargar: diálogo de archivo pendiente"),
    // ── 右键菜单 / 面板 / 交互外设 ───────────────────────────────────
    ("移除探针", "移除探針", "Remove probe", "プローブを削除", "프로브 제거", "Sonde entfernen", "Retirer la sonde", "Quitar sonda"),
    ("添加仿真探针", "新增模擬探針", "Add simulation probe", "シミュレーションプローブを追加", "시뮬레이션 프로브 추가", "Simulationssonde hinzufügen", "Ajouter sonde de simulation", "Añadir sonda de simulación"),
    ("放置网络标签（本地）", "放置網路標籤（本地）", "Place net label (local)", "ネットラベル配置（ローカル）", "네트 라벨 배치 (로컬)", "Netzlabel platzieren (lokal)", "Placer étiquette (locale)", "Colocar etiqueta (local)"),
    ("放置网络标签（全局）", "放置網路標籤（全域）", "Place net label (global)", "ネットラベル配置（グローバル）", "네트 라벨 배치 (전역)", "Netzlabel platzieren (global)", "Placer étiquette (globale)", "Colocar etiqueta (global)"),
    ("切换远程标签接线", "切換遠端標籤接線", "Toggle remote label wiring", "リモートラベル配線を切替", "원격 라벨 배선 전환", "Remote-Label-Verdrahtung umschalten", "Basculer câblage par étiquette", "Alternar cableado por etiqueta"),
    ("模块化远程标签接线", "模組化遠端標籤接線", "Modular remote labels", "モジュール化リモートラベル", "모듈식 원격 라벨", "Modulare Remote-Labels", "Étiquettes modulaires", "Etiquetas remotas modulares"),
    ("切换全部实体走线", "切換全部實體走線", "Switch all to physical wires", "すべて物理配線に切替", "모두 물리적 배선으로 전환", "Alle auf physische Leitungen umschalten", "Tout passer en fils physiques", "Cambiar todo a cables físicos"),
    ("已切换为模块化远程标签接线", "已切換為模組化遠端標籤接線", "Switched to modular remote label wiring", "モジュール化リモートラベル配線に切替", "모듈식 원격 라벨 배선으로 전환됨", "Auf modulare Remote-Labels umgeschaltet", "Basculé en étiquettes modulaires", "Cambiado a etiquetas modulares"),
    ("已切换为全部实体走线", "已切換為全部實體走線", "Switched all nets to physical wires", "全ネットを物理配線に切替", "모든 네트를 물리적 배선으로 전환됨", "Alle Netze auf physische Leitungen umgeschaltet", "Tous les réseaux en fils physiques", "Todas las redes a cables físicos"),
    ("远程标记网", "遠端標記網路", "Remote nets", "リモートネット", "원격 네트", "Remote-Netze", "Réseaux distants", "Redes remotas"),
    ("网络属性", "網路屬性", "Net properties", "ネットプロパティ", "네트 속성", "Netzeigenschaften", "Propriétés du réseau", "Propiedades de red"),
    ("按 E 或点击下方输入框无痕重命名", "按 E 或點擊下方輸入框無痕重新命名", "Press E or click below to rename inline", "E キーまたは下欄クリックで名前変更", "E 키 또는 아래 입력란을 눌러 이름 바꾸기", "E drücken oder unten klicken zum Umbenennen", "Appuyez sur E ou cliquez ci-dessous pour renommer", "Pulse E o haga clic abajo para renombrar"),
    ("网络名称", "網路名稱", "Net name", "ネット名", "네트 이름", "Netzname", "Nom du réseau", "Nombre de red"),
    ("切换为实体走线", "切換為實體走線", "Switch to physical wire", "物理配線に切替", "물리적 배선으로 전환", "Auf physische Leitung umschalten", "Passer en fil physique", "Cambiar a cable físico"),
    ("切换为远程标签接线", "切換為遠端標籤接線", "Switch to remote label", "リモートラベルに切替", "원격 라벨로 전환", "Auf Remote-Label umschalten", "Passer en étiquette distante", "Cambiar a etiqueta remota"),
    ("连接引脚", "連接腳位", "Connected pins", "接続ピン", "연결된 핀", "Verbundene Pins", "Broches connectées", "Pines conectados"),
    ("选中网络", "選取網路", "Selected net", "選択ネット", "선택된 네트", "Ausgewähltes Netz", "Réseau sélectionné", "Red seleccionada"),
    ("Wi-Fi / 网络调用", "Wi-Fi / 網路呼叫", "Wi-Fi / HTTP Call", "Wi-Fi / HTTP 通信", "Wi-Fi / HTTP 호출", "Wi-Fi / HTTP-Aufruf", "Wi-Fi / Appel HTTP", "Wi-Fi / Llamada HTTP"),
    ("GET 状态", "GET 狀態", "GET Status", "GET ステータス", "GET 상태", "GET Status", "GET État", "GET Estado"),
    ("POST 呼叫", "POST 呼叫", "POST Ring", "POST 呼出", "POST 호출", "POST Klingeln", "POST Appel", "POST Llamada"),
    ("POST 开锁", "POST 開鎖", "POST Unlock", "POST 解錠", "POST 잠금 해제", "POST Entsperren", "POST Déverrouiller", "POST Desbloquear"),
    ("4×4 矩阵键盘交互", "4×4 矩陣鍵盤互動", "4×4 Matrix Keypad", "4×4 マトリクスキーパッド", "4×4 매트릭스 키패드", "4×4 Matrix-Tastatur", "Clavier matriciel 4×4", "Teclado matricial 4×4"),
    ("最近按键", "最近按鍵", "Last key", "直近キー", "최근 키", "Letzte Taste", "Dernière touche", "Última tecla"),
    ("输入缓冲", "輸入緩衝", "Input buffer", "入力バッファ", "입력 버퍼", "Eingabepuffer", "Tampon d'entrée", "Búfer de entrada"),
    ("清空输入", "清空輸入", "Clear buffer", "バッファ消去", "버퍼 지우기", "Puffer leeren", "Vider le tampon", "Vaciar búfer"),
    ("RC522 IC/NFC 卡片测试", "RC522 IC/NFC 卡片測試", "RC522 IC/NFC Card Test", "RC522 IC/NFC カードテスト", "RC522 IC/NFC 카드 테스트", "RC522 IC/NFC-Kartentest", "Test carte IC/NFC RC522", "Prueba tarjeta IC/NFC RC522"),
    ("从文件加载卡片测试数据…", "從檔案載入卡片測試資料…", "Load card test file…", "カードテストファイル読込…", "카드 테스트 파일 불러오기…", "Kartentestdatei laden…", "Charger fichier carte…", "Cargar archivo de tarjeta…"),
    ("靠近刷卡", "靠近刷卡", "Tap card", "カードをかざす", "카드 태그", "Karte auflegen", "Approcher la carte", "Acercar tarjeta"),
    ("蜂鸣器系统发声", "蜂鳴器系統發聲", "Buzzer System Audio", "ブザーシステム音声", "부저 시스템 오디오", "Summer Systemaudio", "Audio système buzzer", "Audio del sistema zumbador"),
    ("系统声音：已开启", "系統聲音：已開啟", "System audio: ON", "システム音声: ON", "시스템 오디오: 켜짐", "Systemaudio: EIN", "Audio système : ACTIVÉ", "Audio del sistema: ON"),
    ("系统声音：已静音", "系統聲音：已靜音", "System audio: Muted", "システム音声: ミュート", "시스템 오디오: 음소거", "Systemaudio: Stumm", "Audio système : Muet", "Audio del sistema: Silenciado"),
    ("立即鸣响测试 (2.7kHz)", "立即鳴響測試 (2.7kHz)", "Test Beep (2.7kHz)", "テスト発音 (2.7kHz)", "테스트 비프음 (2.7kHz)", "Testton (2.7kHz)", "Bip test (2.7kHz)", "Pitido de prueba (2.7kHz)"),
    ("蜂鸣器已通过系统音频鸣响", "蜂鳴器已透過系統音訊鳴響", "Buzzer beeped via system audio", "ブザーがシステム音声で鳴動しました", "부저가 시스템 오디오로 울렸습니다", "Summer über Systemaudio abgespielt", "Buzzer joué via audio système", "Zumbador reproducido por audio del sistema"),
    ("系统麦克风采集", "系統麥克風擷取", "System Microphone", "システムマイク", "시스템 마이크", "Systemmikrofon", "Microphone système", "Micrófono del sistema"),
    ("停止系统麦克风", "停止系統麥克風", "Stop System Mic", "システムマイク停止", "시스템 마이크 중지", "Systemmikrofon stoppen", "Arrêter micro système", "Detener micrófono"),
    ("开启系统麦克风采集", "開啟系統麥克風擷取", "Start System Mic", "システムマイク開始", "시스템 마이크 시작", "Systemmikrofon starten", "Démarrer micro système", "Iniciar micrófono"),
    ("白名单门禁卡", "白名單門禁卡", "Authorized Door Card", "許可済みドアカード", "허용된 출입 카드", "Autorisierte Tür-Karte", "Carte d'accès autorisée", "Tarjeta autorizada"),
    ("访客临时卡", "訪客臨時卡", "Guest Temp Card", "ゲスト一時カード", "방문자 임시 카드", "Gast-Zeitkarte", "Carte invité temporaire", "Tarjeta temporal invitado"),
    ("未授权测试卡", "未授權測試卡", "Unauthorized Test Card", "未承認テストカード", "미승인 테스트 카드", "Unautorisierte Testkarte", "Carte test non autorisée", "Tarjeta de prueba no autorizada"),
    ("IC/NFC 卡", "IC/NFC 卡", "IC/NFC Card", "IC/NFC カード", "IC/NFC 카드", "IC/NFC-Karte", "Carte IC/NFC", "Tarjeta IC/NFC"),
    ("文件里未解析到任何有效卡片 UID", "檔案裡未解析到任何有效卡片 UID", "No valid card UID found in file", "ファイルに有効なカード UID が見つかりません", "파일에서 유효한 카드 UID를 찾을 수 없습니다", "Keine gültige Karten-UID in Datei", "Aucun UID de carte valide dans le fichier", "No se encontró UID de tarjeta válido"),
    ("麦克风采集已停止", "麥克風擷取已停止", "Microphone capture stopped", "マイク収録を停止しました", "마이크 캡처가 중지되었습니다", "Mikrofonaufnahme gestoppt", "Capture micro arrêtée", "Captura de micrófono detenida"),
    ("正在启动系统麦克风…", "正在啟動系統麥克風…", "Starting system microphone…", "システムマイクを起動中…", "시스템 마이크 시작 중…", "Systemmikrofon wird gestartet…", "Démarrage du micro système…", "Iniciando micrófono del sistema…"),
    ("系统摄像头采集", "系統攝影機擷取", "System Camera", "システムカメラ", "시스템 카메라", "Systemkamera", "Caméra système", "Cámara del sistema"),
    ("停止系统摄像头", "停止系統攝影機", "Stop System Camera", "システムカメラ停止", "시스템 카메라 중지", "Systemkamera stoppen", "Arrêter caméra système", "Detener cámara"),
    ("开启系统摄像头采集", "開啟系統攝影機擷取", "Start System Camera", "システムカメラ開始", "시스템 카메라 시작", "Systemkamera starten", "Démarrer caméra système", "Iniciar cámara"),
    ("摄像头采集已停止", "攝影機擷取已停止", "Camera capture stopped", "カメラ収録を停止しました", "카메라 캡처가 중지되었습니다", "Kameraaufnahme gestoppt", "Capture caméra arrêtée", "Captura de cámara detenida"),
    ("正在启动系统摄像头…", "正在啟動系統攝影機…", "Starting system camera…", "システムカメラを起動中…", "시스템 카메라 시작 중…", "Systemkamera wird gestartet…", "Démarrage de la caméra…", "Iniciando cámara del sistema…"),
    ("系统摄像头真彩实时推流中", "系統攝影機真彩即時推流中", "System camera streaming (true color)", "システムカメラ フルカラー配信中", "시스템 카메라 트루컬러 스트리밍 중", "Systemkamera-Stream aktiv (Echtfarbe)", "Flux caméra système actif (vraies couleurs)", "Cámara del sistema transmitiendo (color real)"),
    // ── 12 大器件库分类 ──────────────────────────────────────────────
    ("微控制器 MCU", "微控制器 MCU", "MCUs", "マイコン (MCU)", "마이크로컨트롤러 (MCU)", "Mikrocontroller (MCU)", "Microcontrôleurs (MCU)", "Microcontroladores (MCU)"),
    ("基础无源器件", "基礎被動元件", "Passives", "受動部品", "수동 소자", "Passive Bauteile", "Composants passifs", "Componentes pasivos"),
    ("分立半导体", "分立半導體", "Semiconductors", "ディスクリート半導体", "개별 반도체", "Halbleiter", "Semi-conducteurs", "Semiconductores"),
    ("电源管理", "電源管理", "Power & Regulators", "電源管理", "전원 관리", "Stromversorgung", "Alimentation", "Alimentación"),
    ("显示与视觉", "顯示與視覺", "Displays & Vision", "ディスプレイ・映像", "디스플레이·비전", "Displays & Optik", "Affichage & Vision", "Pantallas y Visión"),
    ("传感器", "感測器", "Sensors", "センサー", "센서", "Sensoren", "Capteurs", "Sensores"),
    ("通信与无线", "通訊與無線", "Comms & Wireless", "通信・ワイヤレス", "통신·무선", "Kommunikation & Funk", "Communication & Sans fil", "Comunicación e Inalámbrico"),
    ("逻辑与接口", "邏輯與介面", "Logic & Interface", "ロジック・I/F", "로직·인터페이스", "Logik & Schnittstellen", "Logique & Interfaces", "Lógica e Interfaz"),
    ("音频外设", "音訊周邊", "Audio", "オーディオ", "오디오", "Audio", "Audio", "Audio"),
    ("交互与指示", "互動與指示", "Input & Indicators", "入力・インジケータ", "입력·표시기", "Eingabe & Anzeige", "Entrée & Indicateurs", "Entrada e Indicadores"),
    ("接插件", "連接器", "Connectors", "コネクタ", "커넥터", "Steckverbinder", "Connecteurs", "Conectores"),
    ("协议仿真与仪器", "協定模擬與儀器", "Simulators & Instruments", "プロトコル・計測器", "프로토콜 시뮬레이터", "Protokoll & Messgeräte", "Simulateurs & Instruments", "Simuladores e Instrumentos"),
    // ── 语言名称 ─────────────────────────────────────────────────────
    ("简体中文", "簡體中文", "Simplified Chinese", "簡体字中国語", "중국어 간체", "Chinesisch (vereinfacht)", "Chinois simplifié", "Chino simplificado"),
    ("繁體中文", "繁體中文", "Traditional Chinese", "繁体字中国語", "중국어 번체", "Chinesisch (traditionell)", "Chinois traditionnel", "Chino tradicional"),
    ("日本語", "日本語", "Japanese", "日本語", "일본어", "Japanisch", "Japonais", "Japonés"),
    // ── 实时交互 / 协议终端 / 文本 / 导出 ─────────────────────────────
    ("实时交互与状态", "即時互動與狀態", "Live Controls & State", "ライブ操作・状態", "실시간 제어 및 상태", "Live-Steuerung & Status", "Contrôles & État", "Controles y Estado"),
    ("输出引脚", "輸出腳位", "Output Pins", "出力ピン", "출력 핀", "Ausgangspins", "Broches de sortie", "Pines de salida"),
    ("协议仿真终端", "協定模擬終端", "Protocol Simulator Console", "プロトコル端末", "프로토콜 터미널", "Protokoll-Konsole", "Console protocole", "Consola de protocolo"),
    ("发送测试帧 1", "傳送測試幀 1", "Send Frame 1", "テストフレーム1送信", "테스트 프레임 1 전송", "Testframe 1 senden", "Envoyer trame 1", "Enviar trama 1"),
    ("发送测试帧 2", "傳送測試幀 2", "Send Frame 2", "テストフレーム2送信", "테스트 프레임 2 전송", "Testframe 2 senden", "Envoyer trame 2", "Enviar trama 2"),
    ("清空日志", "清空日誌", "Clear Log", "ログ消去", "로그 지우기", "Protokoll leeren", "Effacer le journal", "Limpiar registro"),
    ("暂无收发帧记录", "暫無收發幀記錄", "No frames yet", "フレーム履歴なし", "프레임 기록 없음", "Noch keine Frames", "Aucune trame", "Sin tramas aún"),
    ("双击", "雙擊", "double-click", "ダブルクリック", "더블 클릭", "Doppelklick", "double-clic", "doble clic"),
    ("放置总线", "放置匯流排", "Place bus", "バスを配置", "버스 배치", "Bus platzieren", "Placer un bus", "Colocar bus"),
    ("删除总线", "刪除匯流排", "Delete bus", "バスを削除", "버스 삭제", "Bus löschen", "Supprimer le bus", "Eliminar bus"),
    ("原理图画布", "原理圖畫布", "Schematic canvas", "回路図キャンバス", "회로도 캔버스", "Schaltplanfläche", "Canevas de schéma", "Lienzo del esquema"),
    ("查找位号 / 网名", "尋找位號 / 網名", "Find refdes / net", "リファレンス / ネット検索", "부품번호 / 네트 찾기", "Referenz / Netz suchen", "Chercher réf. / réseau", "Buscar ref. / red"),
    ("探针", "探針", "Probe", "プローブ", "프로브", "Sonde", "Sonde", "Sonda"),
    ("时间轴", "時間軸", "Timeline", "タイムライン", "타임라인", "Zeitleiste", "Chronologie", "Línea de tiempo"),
    ("滚轮缩放 · Shift+滚轮平移", "滾輪縮放 · Shift+滾輪平移", "Wheel to zoom · Shift+wheel to pan", "ホイールで拡大縮小 · Shift+ホイールで移動", "휠 확대/축소 · Shift+휠 이동", "Mausrad zoomen · Shift+Rad verschieben", "Molette zoom · Shift+molette déplacer", "Rueda zoom · Shift+rueda mover"),
    ("波形", "波形", "Waves", "波形", "파형", "Wellenform", "Formes d'onde", "Ondas"),
    ("专注", "專注", "Zen", "集中", "집중", "Fokus", "Focus", "Enfoque"),
    ("专注模式", "專注模式", "Zen Mode", "集中モード", "집중 모드", "Fokusmodus", "Mode focus", "Modo enfoque"),
    ("固件与仿真", "韌體與模擬", "Firmware & Simulation", "ファームウェア・模擬", "펌웨어 및 시뮬레이션", "Firmware & Simulation", "Firmware & Simulation", "Firmware y Simulación"),
    ("文本", "文字", "Text", "テキスト", "텍스트", "Text", "Texte", "Texto"),
    ("文本标注", "文字標註", "Text Note", "テキスト注釈", "텍스트 메모", "Textnotiz", "Note texte", "Nota de texto"),
    ("文本元素", "文字元素", "Text Element", "テキスト要素", "텍스트 요소", "Textelement", "Élément texte", "Elemento de texto"),
    ("文本内容", "文字內容", "Content", "内容", "내용", "Inhalt", "Contenu", "Contenido"),
    ("样式", "樣式", "Style", "スタイル", "스타일", "Stil", "Style", "Estilo"),
    ("加粗", "粗體", "Bold", "太字", "굵게", "Fett", "Gras", "Negrita"),
    ("边框", "邊框", "Box", "枠線", "테두리", "Rahmen", "Cadre", "Borde"),
    ("颜色", "顏色", "Color", "色", "색상", "Farbe", "Couleur", "Color"),
    ("导出", "匯出", "Export", "エクスポート", "내보내기", "Exportieren", "Exporter", "Exportar"),
    ("导出 KiCad", "匯出 KiCad", "Export KiCad", "KiCad 出力", "KiCad 내보내기", "KiCad exportieren", "Exporter KiCad", "Exportar KiCad"),
    ("导出立创EDA", "匯出立創EDA", "Export EasyEDA", "EasyEDA 出力", "EasyEDA 내보내기", "EasyEDA exportieren", "Exporter EasyEDA", "Exportar EasyEDA"),
    ("导出 SPICE", "匯出 SPICE", "Export SPICE", "SPICE 出力", "SPICE 내보내기", "SPICE exportieren", "Exporter SPICE", "Exportar SPICE"),
    ("导出 BOM", "匯出 BOM", "Export BOM", "BOM 出力", "BOM 내보내기", "BOM exportieren", "Exporter BOM", "Exportar BOM"),
    (".pdf · 矢量打印原理图", ".pdf · 向量列印原理圖", ".pdf · Printable vector schematic", ".pdf · ベクター印刷回路図", ".pdf · 인쇄용 벡터 회로도", ".pdf · Druckbarer Vektor-Schaltplan", ".pdf · Schéma vectoriel imprimable", ".pdf · Esquema vectorial imprimible"),
    (".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9", ".kicad_sch · KiCad 7/8/9"),
    (".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA", ".easyeda.json · EasyEDA"),
    (".svg · 矢量图形", ".svg · 向量圖形", ".svg · Vector graphic", ".svg · ベクター画像", ".svg · 벡터 그래픽", ".svg · Vektorgrafik", ".svg · Image vectorielle", ".svg · Gráfico vectorial"),
    (".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice", ".cir · LTspice / ngspice"),
    (".bom.csv · 物料清单", ".bom.csv · 物料清單", ".bom.csv · Bill of Materials", ".bom.csv · 部品表 (BOM)", ".bom.csv · 자재 명세서 (BOM)", ".bom.csv · Stückliste (BOM)", ".bom.csv · Nomenclature (BOM)", ".bom.csv · Lista de materiales"),
    (".znet.json · zhul 仿真网表", ".znet.json · zhul 模擬網表", ".znet.json · zhul simulation netlist", ".znet.json · zhul 模擬ネットリスト", ".znet.json · zhul 시뮬레이션 넷리스트", ".znet.json · zhul Simulations-Netzliste", ".znet.json · netlist simulation zhul", ".znet.json · netlist de simulación zhul"),
    (".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts", ".waves.html · ECharts"),
    ("器件库 ✓", "元件庫 ✓", "Library ✓", "部品ライブラリ ✓", "부품 라이브러리 ✓", "Bauteile ✓", "Composants ✓", "Componentes ✓"),
    ("属性栏", "屬性欄", "Inspector", "プロパティ", "속성 패널", "Eigenschaften", "Propriétés", "Propiedades"),
    ("属性栏 ✓", "屬性欄 ✓", "Inspector ✓", "プロパティ ✓", "속성 패널 ✓", "Eigenschaften ✓", "Propriétés ✓", "Propiedades ✓"),
    ("时间轴 ✓", "時間軸 ✓", "Timeline ✓", "タイムライン ✓", "타임라인 ✓", "Zeitleiste ✓", "Chronologie ✓", "Línea de tiempo ✓"),
    ("重置窗口布局", "重設視窗配置", "Reset Layout", "レイアウトをリセット", "레이아웃 초기화", "Layout zurücksetzen", "Réinitialiser disposition", "Restablecer diseño"),
    ("已重置窗口布局", "已重設視窗配置", "Window layout reset", "ウィンドウレイアウトをリセットしました", "창 레이아웃이 초기화되었습니다", "Fensterlayout zurückgesetzt", "Disposition réinitialisée", "Diseño de ventana restablecido"),
    // ── 事件日志 / 命中提示 ──────────────────────────────────────────
    ("场景已修改", "場景已修改", "Scene modified", "シートを変更しました", "시트 수정됨", "Blatt geändert", "Feuille modifiée", "Hoja modificada"),
    ("已导出", "已匯出", "Exported", "エクスポート済み", "내보내기 완료", "Exportiert", "Exporté", "Exportado"),
    ("右键菜单", "右鍵選單", "Context menu", "コンテキストメニュー", "컨텍스트 메뉴", "Kontextmenü", "Menu contextuel", "Menú contextual"),
    ("悬空", "懸空", "unconnected", "未接続", "연결 안 됨", "unbeschaltet", "non connectée", "sin conectar"),
    ("交叉选择（右→左）", "交叉選取（右→左）", "Crossing selection (right→left)", "交差選択（右→左）", "교차 선택 (오른쪽→왼쪽)", "Kreuzende Auswahl (rechts→links)", "Sélection croisée (droite→gauche)", "Selección cruzada (derecha→izquierda)"),
    ("窗选（左→右）", "框選（左→右）", "Window selection (left→right)", "窓選択（左→右）", "창 선택 (왼쪽→오른쪽)", "Fensterauswahl (links→rechts)", "Sélection fenêtre (gauche→droite)", "Selección ventana (izquierda→derecha)"),
    ("还没有探针：右键网络 → 添加仿真探针", "還沒有探針：右鍵網路 → 新增模擬探針", "No probes yet: right-click a net → add a simulation probe", "プローブ未設定: ネット右クリック → 模擬プローブを追加", "프로브 없음: 네트 우클릭 → 시뮬레이션 프로브 추가", "Noch keine Sonden: Rechtsklick auf Netz → Sonde hinzufügen", "Aucune sonde : clic droit sur réseau → ajouter une sonde", "Sin sondas: clic derecho en red → añadir sonda"),
    // ── MCU 型号与固件上传/运行 ──────────────────────────────────────
    ("芯片型号与固件", "晶片型號與韌體", "MCU Model & Firmware", "MCU 型番・ファームウェア", "MCU 모델 및 펌웨어", "MCU-Modell & Firmware", "Modèle MCU & Firmware", "Modelo MCU y Firmware"),
    ("固件", "韌體", "Firmware", "ファームウェア", "펌웨어", "Firmware", "Firmware", "Firmware"),
    ("未加载固件", "未載入韌體", "No firmware loaded", "ファームウェア未読込", "펌웨어 없음", "Keine Firmware geladen", "Aucun firmware chargé", "Sin firmware cargado"),
    ("上传 .hex/.bin", "上傳 .hex/.bin", "Upload .hex/.bin", ".hex/.bin を読込", ".hex/.bin 업로드", ".hex/.bin hochladen", "Charger .hex/.bin", "Cargar .hex/.bin"),
    ("运行仿真", "執行模擬", "Run Sim", "シミュレーション実行", "시뮬레이션 실행", "Simulation starten", "Lancer simulation", "Ejecutar simulación"),
    ("仿真中…", "模擬中…", "Simulating…", "シミュレーション中…", "시뮬레이션 중…", "Simuliert…", "Simulation…", "Simulando…"),
    ("停止", "停止", "Stop", "停止", "중지", "Stopp", "Arrêter", "Detener"),
    ("仿真时长", "模擬時長", "Duration", "模擬時間", "시뮬레이션 시간", "Simulationsdauer", "Durée simulation", "Duración sim."),
    ("仿真步长", "模擬步長", "Step (dt)", "ステップ幅", "스텝 간격", "Schrittweite", "Pas de temps", "Paso de sim."),
    ("步长", "步長", "dt", "ステップ", "스텝", "Schritt", "Pas", "Paso"),
    ("示例", "範例", "Examples", "サンプル", "예제", "Beispiele", "Exemples", "Ejemplos"),
    ("项目", "專案", "Projects", "プロジェクト", "프로젝트", "Projekte", "Projets", "Proyectos"),
    ("打开项目…", "開啟專案…", "Open Project…", "プロジェクトを開く…", "프로젝트 열기…", "Projekt öffnen…", "Ouvrir projet…", "Abrir proyecto…"),
    ("最近项目", "最近專案", "Recent Projects", "最近のプロジェクト", "최근 프로젝트", "Letzte Projekte", "Projets récents", "Proyectos recientes"),
    ("内置示例", "內建範例", "Built-in Examples", "内蔵サンプル", "내장 예제", "Integrierte Beispiele", "Exemples intégrés", "Ejemplos integrados"),
    ("WiFi 门铃 · 门口终端 DOOR-01", "WiFi 門鈴 · 門口終端 DOOR-01", "WiFi Doorbell · Outdoor DOOR-01", "WiFi ドアホン · 玄関機 DOOR-01", "WiFi 도어벨 · 현관 단말 DOOR-01", "WiFi-Türklingel · Außen DOOR-01", "Sonnette WiFi · Extérieur DOOR-01", "Timbre WiFi · Exterior DOOR-01"),
    ("WiFi 门铃 · 室内终端 IN-01", "WiFi 門鈴 · 室內終端 IN-01", "WiFi Doorbell · Indoor IN-01", "WiFi ドアホン · 室内機 IN-01", "WiFi 도어벨 · 실내 단말 IN-01", "WiFi-Türklingel · Innen IN-01", "Sonnette WiFi · Intérieur IN-01", "Timbre WiFi · Interior IN-01"),
    ("ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 锁", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 鎖", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V Lock", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 錠", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V 잠금", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · 12V-Schloss", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · Serrure 12V", "ESP32-S3 · OV2640 · I²S · RC522 · PCF8574 · Cerradura 12V"),
    ("ESP32-S3 · ILI9341 2.8\" · I²S · 3键 · 蜂鸣器", "ESP32-S3 · ILI9341 2.8\" · I²S · 3鍵 · 蜂鳴器", "ESP32-S3 · ILI9341 2.8\" · I²S · 3-Key · Buzzer", "ESP32-S3 · ILI9341 2.8\" · I²S · 3キー · ブザー", "ESP32-S3 · ILI9341 2.8\" · I²S · 3키 · 부저", "ESP32-S3 · ILI9341 2.8\" · I²S · 3-Tasten · Summer", "ESP32-S3 · ILI9341 2.8\" · I²S · 3 touches · Buzzer", "ESP32-S3 · ILI9341 2.8\" · I²S · 3 teclas · Zumbador"),
    ("STM32 流水灯", "STM32 流水燈", "STM32 LED Chaser", "STM32 LED チェイサー", "STM32 LED 순차 점등", "STM32 LED-Lauflicht", "STM32 Chenillard LED", "STM32 Secuenciador LED"),
    ("STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED", "STM32 + SSD1306 OLED"),
    ("ESP32-S3 GPIO45 闪烁", "ESP32-S3 GPIO45 閃爍", "ESP32-S3 GPIO45 Blink", "ESP32-S3 GPIO45 Lチカ", "ESP32-S3 GPIO45 점멸", "ESP32-S3 GPIO45 Blinken", "ESP32-S3 GPIO45 Clignotement", "ESP32-S3 GPIO45 Parpadeo"),
    ("AVR ADC 采样", "AVR ADC 採樣", "AVR ADC Sampling", "AVR ADC サンプリング", "AVR ADC 샘플링", "AVR ADC-Abtastung", "Échantillonnage ADC AVR", "Muestreo ADC AVR"),
    ("8051 基础 LED", "8051 基礎 LED", "8051 Basic LED", "8051 基本 LED", "8051 기본 LED", "8051 Basis-LED", "LED de base 8051", "LED básico 8051"),
    ("板框外形", "板框外形", "Board Outline", "基板外形", "보드 외형", "Platinenform", "Contour PCB", "Contorno PCB"),
    ("矩形", "矩形", "Rect", "矩形", "직사각형", "Rechteck", "Rect.", "Rect."),
    ("圆角", "圓角", "Rounded", "角丸", "둥근", "Abgerundet", "Arrondi", "Redond."),
    ("圆形", "圓形", "Circle", "円形", "원형", "Kreis", "Cercle", "Círculo"),
    ("跑道形", "跑道形", "Stadium", "長円", "타원형", "Stadion", "Stade", "Estadio"),
    ("八角", "八角", "Octagon", "八角形", "팔각형", "Achteck", "Octogone", "Octágono"),
    ("L 形", "L 形", "L-Shape", "L字型", "L자형", "L-Form", "Forme L", "Forma L"),
    ("圆角 R (mm)", "圓角 R (mm)", "Corner R (mm)", "角R (mm)", "모서리 R (mm)", "Eckenradius (mm)", "Rayon R (mm)", "Radio R (mm)"),
    ("安装孔", "安裝孔", "Mounting Holes", "取付穴", "마운팅 홀", "Montagelöcher", "Trous de fixation", "Orificios montaje"),
    ("无", "無", "None", "なし", "없음", "Keine", "Aucun", "Ninguno"),
    ("已增量同步（保留现有布局与走线）", "已增量同步（保留現有佈局與走線）", "Incremental ECO synced (layout & traces kept)", "差分同期完了（配置・配線を保持）", "증분 동기화 완료 (배치·배선 유지)", "Inkrementell synchronisiert (Layout erhalten)", "Synchro incrémentale (routage conservé)", "Sincronizado incrementalmente (trazas conservadas)"),
    ("已增量同步原理图", "已增量同步原理圖", "Incremental schematic synced", "回路図を差分同期しました", "회로도 증분 동기화 완료", "Schaltplan inkrementell synchronisiert", "Schéma synchronisé incrémentalement", "Esquema sincronizado incrementalmente"),
    ("已撤销 PCB 操作", "已復原 PCB 操作", "PCB action undone", "PCB操作を元に戻しました", "PCB 작업 실행 취소됨", "PCB-Aktion rückgängig gemacht", "Action PCB annulée", "Acción PCB deshecha"),
    ("已重做 PCB 操作", "已重做 PCB 操作", "PCB action redone", "PCB操作をやり直しました", "PCB 작업 다시 실행됨", "PCB-Aktion wiederholt", "Action PCB rétablie", "Acción PCB rehecha"),
    ("已删除选中走线", "已刪除選中走線", "Selected trace deleted", "選択配線を削除しました", "선택한 배선 삭제됨", "Ausgewählte Leiterbahn gelöscht", "Piste sélectionnée supprimée", "Traza seleccionada eliminada"),
    ("手动走线", "手動走線", "Route Trace", "手動配線", "수동 배선", "Leiterbahn verlegen", "Routage manuel", "Enrutar traza"),
    ("已退出手动走线", "已退出手動走線", "Exited manual routing", "手動配線を終了しました", "수동 배선 종료", "Manuelles Routing beendet", "Routage manuel quitté", "Salió del enrutado manual"),
    ("手动走线：左键落点 · V 过孔换层 · 右键/Esc 结束", "手動走線：左鍵落點 · V 過孔換層 · 右鍵/Esc 結束", "Route: Click to place · V via/layer · Right-click/Esc finish", "手動配線: クリックで配置・Vでビア換層・右クリック/Escで終了", "수동 배선: 클릭 배치 · V 비아/층 전환 · 우클릭/Esc 종료", "Routing: Klick setzen · V Via/Lage · Rechtsklick/Esc fertig", "Routage : clic placer · V via/couche · clic droit/Esc finir", "Enrutar: clic punto · V vía/capa · clic der./Esc terminar"),
    ("当前走线层", "目前走線層", "Active layer", "配線レイヤー", "활성 배선층", "Aktive Lage", "Couche active", "Capa activa"),
    ("手绘模块框", "手繪模組框", "Draw Module Box", "モジュール枠を手描き", "모듈 박스 그리기", "Modulrahmen zeichnen", "Tracer cadre module", "Dibujar marco módulo"),
    ("手绘模块框：左键在画布拖拽拉框（Esc 退出）", "手繪模組框：左鍵在畫布拖曳拉框（Esc 退出）", "Draw Module Box: drag on canvas (Esc to cancel)", "モジュール枠: ドラッグで描画（Escで終了）", "모듈 박스: 드래그하여 그리기 (Esc 취소)", "Modulrahmen: auf Canvas ziehen (Esc abbrechen)", "Cadre module : glisser sur le canevas (Échap)", "Marco módulo: arrastrar en el lienzo (Esc salir)"),
    ("已手绘模块框（双击或按 E 改名，拖右下角缩放）", "已手繪模組框（雙擊或按 E 改名，拖右下角縮放）", "Module box drawn (double-click/E to rename, drag corner to resize)", "モジュール枠を作成（ダブルクリック/Eで改名・右下角で伸縮）", "모듈 박스 생성됨 (더블클릭/E 이름 변경, 모서리 크기 조절)", "Modulrahmen erstellt (Doppelklick/E umbenennen, Ecke ziehen)", "Cadre créé (double-clic/E renommer, coin redimensionner)", "Marco creado (doble clic/E renombrar, esquina escalar)"),
    ("打开左侧器件库", "開啟左側元件庫", "Open component library", "左側の部品ライブラリを開く", "왼쪽 부품 라이브러리 열기", "Bauteilbibliothek öffnen", "Ouvrir la bibliothèque", "Abrir biblioteca de componentes"),
    ("手绘模块框（左键拖拽拉框，拖右下角缩放）", "手繪模組框（左鍵拖曳拉框，拖右下角縮放）", "Draw module box (drag to draw, corner to resize)", "モジュール枠を手描き（ドラッグ作成・角で伸縮）", "모듈 박스 그리기 (드래그 생성, 모서리 크기 조절)", "Modulrahmen zeichnen (ziehen & Ecke skalieren)", "Tracer cadre module (glisser & coin redimensionner)", "Dibujar marco módulo (arrastrar y escalar esquina)"),
    ("PCB 手动走线 / 打过孔换层（F.Cu ↔ B.Cu）", "PCB 手動走線 / 打過孔換層（F.Cu ↔ B.Cu）", "PCB manual trace / drop via & flip layer", "PCB手動配線 / ビア配置・層切替", "PCB 수동 배선 / 비아 배치 및 층 전환", "PCB-Routing / Via setzen & Lage wechseln", "Routage PCB / placer via & changer couche", "Traza PCB / vía y cambio de capa"),
    ("PCB 切换铜层 / 吸附栅格（0.25/0.5/1mm）", "PCB 切換銅層 / 吸附格點（0.25/0.5/1mm）", "PCB switch copper layer / cycle snap grid", "PCB銅層切替 / グリッド切替", "PCB 동박층 전환 / 그리드 간격 전환", "PCB-Kupferlage / Raster umschalten", "Changer couche cuivre / grille PCB", "Cambiar capa cobre / rejilla PCB"),
    ("就地编辑文本 / 模块框标题 / 网名", "就地編輯文字 / 模組框標題 / 網名", "Inline edit text / module title / net name", "テキスト・枠タイトル・ネット名を直接編集", "텍스트/모듈 제목/네트명 인라인 편집", "Text / Modultitel / Netzname direkt bearbeiten", "Modifier texte / titre cadre / nom de réseau", "Editar texto / título marco / nombre de red"),
    ("拖拽板框右下角手柄实时调整 PCB 尺寸", "拖曳板框右下角手把即時調整 PCB 尺寸", "Drag board bottom-right handle to resize PCB", "基板右下角ハンドルをドラッグしてサイズ変更", "보드 우하단 핸들을 드래그해 PCB 크기 조절", "Platinenecke ziehen für PCB-Größe", "Glisser le coin inférieur droit pour redimensionner", "Arrastrar esquina inferior derecha para escalar PCB"),
    ("PCB: 拖角点", "PCB: 拖角點", "PCB: Corner", "PCB: 角ドラッグ", "PCB: 모서리", "PCB: Ecke", "PCB : Coin", "PCB: Esquina"),
    ("无线标签", "無線標籤", "Net Label", "ネットラベル", "네트 라벨", "Netzlabel", "Étiquette réseau", "Etiqueta de red"),
    ("无线标签（点引脚定义网名，同名自动无线连通）", "無線標籤（點腳位定義網名，同名自動無線連通）", "Net Label (click pin to name; matching names connect)", "ネットラベル（ピンをクリックして命名、同名で接続）", "네트 라벨 (핀 클릭 후 이름 지정, 동일 이름 자동 연결)", "Netzlabel (Pin klicken & benennen, gleiche Namen verbinden)", "Étiquette réseau (cliquer broche ; noms identiques reliés)", "Etiqueta red (clic pin para nombrar; nombres iguales conectan)"),
    ("无线标签：点击引脚定义网名，同名自动无线连通（Esc 退出）", "無線標籤：點擊腳位定義網名，同名自動無線連通（Esc 退出）", "Net Label: click any pin to name; matching names connect (Esc exit)", "ネットラベル: ピンをクリックして命名（Escで終了）", "네트 라벨: 핀을 클릭해 이름 입력 (Esc 종료)", "Netzlabel: Pin klicken zum Benennen (Esc beenden)", "Étiquette : cliquer une broche pour nommer (Échap)", "Etiqueta: clic en un pin para nombrar (Esc salir)"),
    ("请点击元件引脚放置无线标签（Esc 退出）", "請點擊元件腳位放置無線標籤（Esc 退出）", "Click a component pin to place a Net Label (Esc to exit)", "部品ピンをクリックしてネットラベルを配置（Escで終了）", "부품 핀을 클릭해 네트 라벨을 배치하세요 (Esc 종료)", "Bauteil-Pin anklicken für Netzlabel (Esc beenden)", "Cliquez une broche pour placer l'étiquette (Échap)", "Haga clic en un pin para colocar la etiqueta (Esc salir)"),
    ("已通过同名无线标签连通网络", "已透過同名無線標籤連通網路", "Connected wirelessly via matching net label", "同名ネットラベルでワイヤレス接続しました", "동일 네트 라벨로 무선 연결됨", "Über gleiches Netzlabel drahtlos verbunden", "Connecté sans fil via étiquette identique", "Conectado inalámbricamente por etiqueta igual"),
    ("测距尺", "測距尺", "Measure", "距離測定", "거리 측정", "Messen", "Mesurer", "Medir"),
    ("高亮网", "高亮網", "Net", "ネット", "네트", "Netz", "Réseau", "Red"),
    ("PCB 测距尺：左键点选起止点测量距离（Esc 退出）", "PCB 測距尺：左鍵點選起止點測量距離（Esc 退出）", "Measure: click & drag two points to measure mm (Esc exit)", "距離測定: 2点をドラッグして距離を測定（Escで終了）", "거리 측정: 두 점을 드래그하여 측정 (Esc 종료)", "Messen: zwei Punkte ziehen für Abstand (Esc beenden)", "Mesurer : glisser entre deux points (Échap)", "Medir: arrastrar entre dos puntos (Esc salir)"),
    ("已开启自定义板框顶点编辑（拖拽黄色顶点即可变形）", "已開啟自訂板框頂點編輯（拖曳黃色頂點即可變形）", "Custom outline vertex editing enabled (drag yellow nodes)", "カスタム基板頂点編集を開始（黄色の頂点をドラッグ）", "사용자 정의 보드 꼭짓점 편집 활성화 (노란 점 드래그)", "Benutzerdefinierte Platineneckpunkte aktiv (gelbe Punkte ziehen)", "Édition des sommets activée (glisser les points jaunes)", "Edición de vértices activada (arrastrar nodos amarillos)"),
    ("已恢复参数化板框外形", "已恢復參數化板框外形", "Restored parametric board outline", "標準の基板外形に戻しました", "기본 보드 외형으로 복원됨", "Parametrische Platinenform wiederhergestellt", "Contour paramétrique restauré", "Contorno paramétrico restaurado"),
    ("已添加板内镂空槽（Cutout）", "已新增板內鏤空槽（Cutout）", "Added internal board cutout slot", "基板内カットアウトを追加しました", "보드 내부 컷아웃 슬롯 추가됨", "Internen Platinenausschnitt hinzugefügt", "Découpe interne ajoutée", "Ranura de recorte interna añadida"),
    ("编辑顶点", "編輯頂點", "Edit Vertices", "頂点編集", "꼭짓점 편집", "Eckpunkte", "Sommets", "Vértices"),
    ("恢复预设", "恢復預設", "Reset Shape", "形状を戻す", "기본 외형", "Form zurück", "Réinitialiser", "Restablecer"),
    ("+ 镂空槽", "+ 鏤空槽", "+ Cutout", "+ 抜穴", "+ 컷아웃", "+ Ausschnitt", "+ Découpe", "+ Recorte"),
    ("清除槽", "清除槽", "Clear Cutouts", "抜穴クリア", "컷아웃 삭제", "Ausschn. leer", "Eff. découpes", "Borrar recortes"),
    ("顶/底层覆铜", "頂/底層覆銅", "Top/Bot Copper Pour", "表裏ベタ銅", "상/하층 구리 채움", "Kupferfläche Oben/Unten", "Plan de cuivre Haut/Bas", "Plano de cobre Sup/Inf"),
    ("左对齐", "左對齊", "Align Left", "左揃え", "왼쪽 정렬", "Links ausrichten", "Aligner gauche", "Alinear izq."),
    ("顶对齐", "頂對齊", "Align Top", "上揃え", "위쪽 정렬", "Oben ausrichten", "Aligner haut", "Alinear arriba"),
    ("层视角与单层独显", "層視角與單層獨顯", "Layer View & Solo", "レイヤー表示・単層表示", "레이어 뷰 및 단독 표시", "Lagenansicht & Solo", "Vue couches & Solo", "Vista capas y Solo"),
    ("单层独显", "單層獨顯", "Solo Layer", "単層表示", "단일 층", "Solo-Lage", "Couche seule", "Capa sola"),
    ("独显", "獨顯", "Solo", "単層", "단독", "Solo", "Solo", "Solo"),
    ("翻转背面", "翻轉背面", "Flip Board", "裏面反転", "뒷면 반전", "Rückseite", "Retourner", "Voltear"),
    ("背面镜像", "背面鏡像", "Back View", "裏面", "뒷면", "Rückseite", "Dos", "Reverso"),
    ("已恢复多层叠加显示", "已恢復多層疊加顯示", "Restored multi-layer overlay view", "多層重ね表示に戻しました", "다층 겹침 보기로 복원됨", "Mehrlagenansicht wiederhergestellt", "Vue multicouche restaurée", "Vista multicapa restaurada"),
    ("已翻转至背面视角 (B.Cu)", "已翻轉至背面視角 (B.Cu)", "Flipped to Back View (B.Cu)", "裏面ビュー (B.Cu) に反転しました", "뒷면 뷰 (B.Cu)로 반전됨", "Auf Rückseite (B.Cu) gedreht", "Retourné vue dos (B.Cu)", "Volteado a vista trasera (B.Cu)"),
    ("已切换回正面视角 (F.Cu)", "已切換回正面視角 (F.Cu)", "Switched to Front View (F.Cu)", "表面ビュー (F.Cu) に戻しました", "앞면 뷰 (F.Cu)로 전환됨", "Zur Vorderseite (F.Cu) gewechselt", "Vue face (F.Cu) activée", "Cambiado a vista frontal (F.Cu)"),
    ("编辑板框", "編輯板框", "Edit Outline", "外形編集", "외형 편집", "Kontur bearbeiten", "Éditer contour", "Editar contorno"),
    ("板框编辑：拖黄点变形 · 点绿+加顶点 · 右键删顶点", "板框編輯：拖黃點變形 · 點綠+加頂點 · 右鍵刪頂點", "Outline Edit: drag yellow vertex · click green + to insert · right-click to delete", "外形編集: 黄点ドラッグ・緑+で頂点追加・右クリックで削除", "외형 편집: 노란점 이동 · 초록+ 추가 · 우클릭 삭제", "Kontur: gelb ziehen · grün + einfügen · Rechtsklick löschen", "Contour : jaune déplacer · vert + insérer · clic droit supprimer", "Contorno: amarillo mover · verde + insertar · clic der. borrar"),
    ("画镂空槽", "畫鏤空槽", "Draw Cutout", "抜穴描画", "컷아웃 그리기", "Ausschnitt zeichnen", "Tracer découpe", "Dibujar recorte"),
    ("画镂空槽：左键拖拽开矩形槽（Esc 退出）", "畫鏤空槽：左鍵拖曳開矩形槽（Esc 退出）", "Cutout: drag rectangle to cut board slot (Esc exit)", "抜穴: ドラッグして矩形スロットを作成（Escで終了）", "컷아웃: 드래그하여 사각 슬롯 생성 (Esc 종료)", "Ausschnitt: Rechteck ziehen zum Schneiden (Esc beenden)", "Découpe : glisser un rectangle (Échap quitter)", "Recorte: arrastrar rectángulo (Esc salir)"),
    ("已添加圆形板内镂空孔", "已新增圓形板內鏤空孔", "Added circular internal cutout", "円形カットアウトを追加しました", "원형 내부 컷아웃 추가됨", "Kreisausschnitt hinzugefügt", "Découpe circulaire ajoutée", "Recorte circular añadido"),
    ("已对板框执行 2mm 倒角", "已對板框執行 2mm 倒角", "Chamfered board outline corners by 2mm", "基板角を 2mm 面取りしました", "보드 외형 2mm 모따기 완료", "Platinenecken um 2mm abgefast", "Chanfrein 2mm appliqué au contour", "Biselado de 2mm aplicado al contorno"),
    ("倒角 2mm", "倒角 2mm", "Chamfer 2mm", "面取り 2mm", "모따기 2mm", "Fase 2mm", "Chanfrein 2mm", "Bisel 2mm"),
    ("+ 圆孔槽", "+ 圓孔槽", "+ Round Hole", "+ 丸抜穴", "+ 원형 홀", "+ Rundloch", "+ Trou rond", "+ Orificio"),
    ("导出 / 下载", "匯出 / 下載", "Export / Download", "エクスポート / ダウンロード", "내보내기 / 다운로드", "Exportieren / Download", "Exporter / Télécharger", "Exportar / Descargar"),
    ("导出 3D / 制造包", "匯出 3D / 製造包", "Export 3D / Manufacturing", "3D / 製造データ出力", "3D / 제조 파일 내보내기", "3D / Fertigung exportieren", "Exporter 3D / Fabrication", "Exportar 3D / Fabricación"),
    ("导出制造包 (Gerber/BOM/CPL)", "匯出製造包 (Gerber/BOM/CPL)", "Manufacturing Pack (Gerber/BOM/CPL)", "製造パッケージ出力 (Gerber/BOM/CPL)", "제조 패키지 내보내기 (Gerber/BOM/CPL)", "Fertigungspaket (Gerber/BOM/CPL)", "Pack fabrication (Gerber/BOM/CPL)", "Paquete fabricación (Gerber/BOM/CPL)"),
    (".zip · 嘉立创打样生产包", ".zip · 嘉立創打樣生產包", ".zip · JLCPCB Gerber + BOM + CPL", ".zip · JLCPCB 製造データ一式", ".zip · JLCPCB Gerber + BOM + CPL", ".zip · JLCPCB Gerber + BOM + CPL", ".zip · Gerber + BOM + CPL JLCPCB", ".zip · Gerber + BOM + CPL JLCPCB"),
    ("导出 3D 模型 (glTF 2.0)", "匯出 3D 模型 (glTF 2.0)", "Export 3D Model (glTF 2.0)", "3D モデル出力 (glTF 2.0)", "3D 모델 내보내기 (glTF 2.0)", "3D-Modell exportieren (glTF 2.0)", "Exporter modèle 3D (glTF 2.0)", "Exportar modelo 3D (glTF 2.0)"),
    (".gltf · 带材质单文件 (Blender/Web)", ".gltf · 帶材質單檔 (Blender/Web)", ".gltf · Self-contained colored 3D", ".gltf · カラー付き単一ファイル", ".gltf · 색상 포함 단일 파일", ".gltf · Farbiges 3D-Modell", ".gltf · Modèle 3D coloré autonome", ".gltf · Modelo 3D con color"),
    ("导出 3D 模型 (STL)", "匯出 3D 模型 (STL)", "Export 3D Model (STL)", "3D モデル出力 (STL)", "3D 모델 내보내기 (STL)", "3D-Modell exportieren (STL)", "Exporter modèle 3D (STL)", "Exportar modelo 3D (STL)"),
    (".stl · 3D 打印 / 结构件", ".stl · 3D 列印 / 結構件", ".stl · 3D Printing / Enclosure", ".stl · 3Dプリンタ / 筐体設計", ".stl · 3D 프린팅 / 기구 설계", ".stl · 3D-Druck / Gehäuse", ".stl · Impression 3D / Boîtier", ".stl · Impresión 3D / Carcasa"),
    ("导出 3D 模型 (OBJ + MTL)", "匯出 3D 模型 (OBJ + MTL)", "Export 3D Model (OBJ + MTL)", "3D モデル出力 (OBJ + MTL)", "3D 모델 내보내기 (OBJ + MTL)", "3D-Modell exportieren (OBJ + MTL)", "Exporter modèle 3D (OBJ + MTL)", "Exportar modelo 3D (OBJ + MTL)"),
    (".obj · 含材质库 (Maya/Rhino)", ".obj · 含材質庫 (Maya/Rhino)", ".obj · Wavefront with .mtl", ".obj · マテリアル付き Wavefront", ".obj · 재질 포함 Wavefront", ".obj · Wavefront mit .mtl", ".obj · Wavefront avec .mtl", ".obj · Wavefront con .mtl"),
    ("导出 3D 模型 (STEP)", "匯出 3D 模型 (STEP)", "Export 3D Model (STEP AP214)", "3D モデル出力 (STEP AP214)", "3D 모델 내보내기 (STEP AP214)", "3D-Modell exportieren (STEP AP214)", "Exporter modèle 3D (STEP AP214)", "Exportar modelo 3D (STEP AP214)"),
    (".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360 / FreeCAD", ".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360", ".step · SolidWorks / Fusion 360"),
    ("导出 3D 模型 (PLY)", "匯出 3D 模型 (PLY)", "Export 3D Model (PLY)", "3D モデル出力 (PLY)", "3D 모델 내보내기 (PLY)", "3D-Modell exportieren (PLY)", "Exporter modèle 3D (PLY)", "Exportar modelo 3D (PLY)"),
    (".ply · 彩色三角网格", ".ply · 彩色三角網格", ".ply · Vertex-Colored Mesh", ".ply · 頂点カラーメッシュ", ".ply · 컬러 삼각 메쉬", ".ply · Farbiges Dreiecksnetz", ".ply · Maillage coloré", ".ply · Malla triangular a color"),
    ("另存 PCB 工程", "另存 PCB 工程", "Save PCB Project As...", "PCB プロジェクトを別名保存", "PCB 프로젝트 다른 이름으로 저장", "PCB-Projekt speichern unter...", "Enregistrer projet PCB sous...", "Guardar proyecto PCB como..."),
    (".zpcb.json · 完整 PCB 工程", ".zpcb.json · 完整 PCB 工程", ".zpcb.json · Full PCB Layout & Routes", ".zpcb.json · PCB 設計ファイル", ".zpcb.json · 전체 PCB 프로젝트", ".zpcb.json · Vollständiges PCB-Projekt", ".zpcb.json · Projet PCB complet", ".zpcb.json · Proyecto PCB completo"),
    ("已导出制造包到", "已匯出製造包到", "Exported manufacturing pack to", "製造パッケージを出力しました:", "제조 패키지 내보내기 완료:", "Fertigungspaket exportiert nach", "Pack fabrication exporté vers", "Paquete de fabricación exportado a"),
    ("已导出 3D 模型", "已匯出 3D 模型", "Exported 3D model", "3D モデルを出力しました:", "3D 모델 내보내기 완료:", "3D-Modell exportiert:", "Modèle 3D exporté :", "Modelo 3D exportado:"),
    ("导出失败", "匯出失敗", "Export failed", "エクスポート失敗", "내보내기 실패", "Export fehlgeschlagen", "Échec de l'export", "Error al exportar"),
    ("已保存 PCB 工程到", "已儲存 PCB 工程到", "Saved PCB project to", "PCB プロジェクトを保存しました:", "PCB 프로젝트 저장 완료:", "PCB-Projekt gespeichert unter", "Projet PCB enregistré dans", "Proyecto PCB guardado en"),
    ("PCB 走线模式：45° 斜角", "PCB 走線模式：45° 斜角", "PCB Routing: 45° Miter", "PCB配線モード: 45°斜め", "PCB 배선 모드: 45° 꺾임", "PCB-Routing: 45°-Gehrung", "Routage PCB : 45°", "Enrutado PCB: 45°"),
    ("PCB 走线模式：自由直连", "PCB 走線模式：自由直連", "PCB Routing: Direct", "PCB配線モード: 直線", "PCB 배선 모드: 직선", "PCB-Routing: Direkt", "Routage PCB : direct", "Enrutado PCB: directo"),
    ("已添加板面丝印文字（可直接拖拽移动）", "已新增板面絲印文字（可直接拖曳移動）", "Added silkscreen text (drag to move)", "シルク文字を追加しました（ドラッグ移動可）", "실크스크린 텍스트 추가됨 (드래그 이동)", "Bestückungsdruck-Text hinzugefügt (ziehbar)", "Texte sérigraphie ajouté (glisser pour déplacer)", "Texto serigrafía añadido (arrastrar para mover)"),
    ("已铺设 GND 缝合过孔", "已鋪設 GND 縫合過孔", "Placed GND stitching vias", "GND ステッチビアを配置しました", "GND 스티칭 비아 배치 완료", "GND-Stitching-Vias platziert", "Vias de couture GND placés", "Vías de cosido GND colocadas"),
    ("已开启 3D 透明透视模式（查看内层走线与过孔）", "已開啟 3D 透明透視模式（查看內層走線與過孔）", "3D X-Ray mode enabled (view inner traces & vias)", "3D X線透過モードON（内層配線・ビア表示）", "3D X-Ray 투시 모드 활성화 (내층 배선·비아 표시)", "3D-Röntgenmodus aktiviert (Innenlagen & Vias)", "Mode rayons X 3D activé (couches internes et vias)", "Modo rayos X 3D activado (capas internas y vías)"),
    ("已关闭 3D 透明透视模式", "已關閉 3D 透明透視模式", "3D X-Ray mode disabled", "3D X線透過モードOFF", "3D X-Ray 투시 모드 해제", "3D-Röntgenmodus deaktiviert", "Mode rayons X 3D désactivé", "Modo rayos X 3D desactivado"),
    ("GND 缝合过孔", "GND 縫合過孔", "GND Stitching", "GND ビア配置", "GND 스티칭", "GND-Vias", "Vias GND", "Vías GND"),
    ("+ 丝印文字", "+ 絲印文字", "+ Silk Text", "+ シルク文字", "+ 실크 문자", "+ Drucktext", "+ Texte silk", "+ Texto silk"),
    ("X 光透视", "X 光透視", "3D X-Ray", "3D X線透過", "3D 투시", "3D-Röntgen", "Rayons X 3D", "Rayos X 3D"),
    ("封装宽 W", "封裝寬 W", "Body W", "本体幅 W", "본체 폭 W", "Breite W", "Largeur W", "Ancho W"),
    ("封装高 H", "封裝高 H", "Body H", "本体高 H", "본체 높이 H", "Höhe H", "Hauteur H", "Alto H"),
    ("+ 追加焊盘", "+ 追加焊墊", "+ Add Pad", "+ パッド追加", "+ 패드 추가", "+ Pad hinzufügen", "+ Ajouter pad", "+ Añadir pad"),
    ("导入 3D (.obj)", "匯入 3D (.obj)", "Import 3D (.obj)", "3D 読込 (.obj)", "3D 가져오기 (.obj)", "3D importieren (.obj)", "Importer 3D (.obj)", "Importar 3D (.obj)"),
    ("高速与工艺", "高速與工藝", "High-Speed & Craft", "高速設計・製造", "고속 배선 및 공정", "High-Speed & Fertigung", "Haute vitesse & Finition", "Alta velocidad y proceso"),
    ("泪滴", "淚滴", "Teardrops", "ティアドロップ", "티어드롭", "Teardrops", "Larmes", "Lágrimas"),
    ("推挤布线", "推擠佈線", "Push & Shove", "プッシュ＆ショブ", "밀어내기 배선", "Push & Shove", "Push & Shove", "Empuje de pistas"),
    ("差分对等长", "差分對等長", "Tune Diff Pairs", "差動ペア等長", "차동쌍 길이 맞춤", "Diff-Paare abgleichen", "Accord paires diff.", "Ajustar pares dif."),
    ("Git 变更对比", "Git 變更對比", "Git Diff", "Git 差分比較", "Git 변경 비교", "Git-Diff", "Diff Git", "Diff de Git"),
    ("3D 剖切 (%)", "3D 剖切 (%)", "3D Cutaway (%)", "3D 断面 (%)", "3D 단면 (%)", "3D-Schnitt (%)", "Coupe 3D (%)", "Corte 3D (%)"),
    ("已完成差分对等长绕线，调整对数：", "已完成差分對等長繞線，調整對數：", "Tuned differential pairs:", "差動ペアの等長配線完了（調整ペア数）:", "차동쌍 등길이 배선 완료 (조정 수):", "Differenzpaare abgeglichen:", "Paires différentielles accordées :", "Pares diferenciales ajustados:"),
    ("未检测到差分对走线（需 _P/_N 或 DP/DM 命名）", "未偵測到差分對走線（需 _P/_N 或 DP/DM 命名）", "No differential pairs detected (name nets _P/_N or DP/DM)", "差動ペアが検出されません（_P/_N または DP/DM 命名が必要）", "차동쌍 배선이 감지되지 않음 (_P/_N 또는 DP/DM 명명 필요)", "Keine Differenzpaare erkannt (_P/_N oder DP/DM erforderlich)", "Aucune paire différentielle détectée (_P/_N ou DP/DM)", "No se detectaron pares diferenciales (_P/_N o DP/DM)"),
    ("所有差分对已满足等长容差（≤ 0.3mm）", "所有差分對已滿足等長容差（≤ 0.3mm）", "All differential pairs already within 0.3mm skew", "すべての差動ペアは等長公差内（≤ 0.3mm）です", "모든 차동쌍이 이미 길이 오차(≤ 0.3mm) 이내입니다", "Alle Differenzpaare bereits innerhalb ≤ 0,3mm", "Toutes les paires déjà dans la tolérance (≤ 0,3mm)", "Todos los pares ya cumplen tolerancia (≤ 0.3mm)"),
    ("已绑定自定义 3D 模型", "已綁定自訂 3D 模型", "Bound custom 3D model", "カスタム 3D モデルを設定しました", "사용자 3D 모델 적용 완료", "Benutzerdefiniertes 3D-Modell gebunden", "Modèle 3D personnalisé lié", "Modelo 3D personalizado vinculado"),
    ("无法解析所选 OBJ 3D 模型文件", "無法解析所選 OBJ 3D 模型檔案", "Failed to parse selected OBJ 3D model", "選択した OBJ 3D モデルの解析に失敗しました", "선택한 OBJ 3D 모델을 구문 분석할 수 없습니다", "Ausgewählte OBJ-3D-Datei konnte nicht gelesen werden", "Impossible d'analyser le fichier 3D OBJ sélectionné", "No se pudo analizar el archivo 3D OBJ seleccionado"),
    ("已向选中封装追加焊盘", "已向選取封裝追加焊墊", "Added pad to selected footprint", "選択フットプリントにパッドを追加しました", "선택한 풋프린트에 패드 추가됨", "Pad zum ausgewählten Footprint hinzugefügt", "Pad ajouté à l'empreinte sélectionnée", "Pad añadido a la huella seleccionada"),
    ("当前目录不在 Git 仓库中", "目前目錄不在 Git 儲存庫中", "Current directory is not in a Git repository", "現在のディレクトリは Git リポジトリ内ではありません", "현재 디렉토리는 Git 저장소가 아닙니다", "Aktuelles Verzeichnis ist kein Git-Repository", "Le répertoire courant n'est pas dans un dépôt Git", "El directorio actual no está en un repositorio Git"),
    ("移动", "移動", "Moved", "移動", "이동", "Verschoben", "Déplacés", "Movidos"),
    ("网络", "網路", "Nets", "ネット", "네트", "Netze", "Réseaux", "Redes"),
    ("已存在（无法解析旧版 JSON）", "已存在（無法解析舊版 JSON）", "exists (could not parse previous JSON)", "存在します（旧 JSON を解析不可）", "존재함 (이전 JSON 파싱 불가)", "existiert (altes JSON nicht lesbar)", "existe (ancien JSON illisible)", "existe (JSON anterior ilegible)"),
    ("尚未提交至 Git HEAD", "尚未提交至 Git HEAD", "is not committed to Git HEAD yet", "Git HEAD に未コミットです", "아직 Git HEAD에 커밋되지 않음", "ist noch nicht in Git HEAD committet", "n'est pas encore commité dans Git HEAD", "aún no está confirmado en Git HEAD"),
];

fn pick8(lang: Lang, row: &Row8) -> &'static str {
    match lang {
        Lang::Zh => row.0,
        Lang::ZhTw => row.1,
        Lang::En => row.2,
        Lang::Ja => row.3,
        Lang::Ko => row.4,
        Lang::De => row.5,
        Lang::Fr => row.6,
        Lang::Es => row.7,
    }
}

pub fn t(lang: Lang, zh: &str) -> String {
    if lang == Lang::Zh {
        return zh.to_string();
    }
    DICT.iter()
        .find(|row| row.0 == zh)
        .map(|row| pick8(lang, row).to_string())
        .unwrap_or_else(|| zh.to_string())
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

/// 全部内置组件包 + 内置 MCU 的 8 语种名称表：
/// `(pkg_id, pkg_dir, zh, zh_tw, en, ja, ko, de, fr, es)`
type CompRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);

const COMPONENT_NAMES: &[CompRow] = &[
    // ── 93 个组件包 (`components/*`) ────────────────────────────────
    ("interface.74hc00", "74hc00", "74HC00 四路与非门", "74HC00 四路反及閘", "74HC00 Quad NAND Gate", "74HC00 4回路 NAND ゲート", "74HC00 쿼드 NAND 게이트", "74HC00 4-fach NAND-Gatter", "74HC00 Quad porte NAND", "74HC00 Cuádruple puerta NAND"),
    ("interface.74hc04", "74hc04", "74HC04 六路反相器", "74HC04 六路反相器", "74HC04 Hex Inverter", "74HC04 6回路インバータ", "74HC04 헥스 인버터", "74HC04 6-fach Inverter", "74HC04 Hex inverseur", "74HC04 Inversor séxtuple"),
    ("interface.74hc595", "74hc595", "74HC595 串转并移位寄存器", "74HC595 串轉並移位暫存器", "74HC595 8-Bit Shift Register", "74HC595 8ビットシフトレジスタ", "74HC595 8비트 시프트 레지스터", "74HC595 8-Bit-Schieberegister", "74HC595 Registre à décalage 8 bits", "74HC595 Registro desplazamiento 8 bits"),
    ("interface.a4988", "a4988", "A4988 步进电机驱动器", "A4988 步進馬達驅動器", "A4988 Stepper Motor Driver", "A4988 ステッピングモータドライバ", "A4988 스테퍼 모터 드라이버", "A4988 Schrittmotortreiber", "A4988 Pilote moteur pas à pas", "A4988 Controlador motor paso a paso"),
    ("interface.ads1115", "ads1115", "ADS1115 16位高精度 ADC", "ADS1115 16位元高精度 ADC", "ADS1115 16-Bit ADC (I²C)", "ADS1115 16ビット ADC (I²C)", "ADS1115 16비트 ADC (I²C)", "ADS1115 16-Bit-ADC (I²C)", "ADS1115 CAN 16 bits (I²C)", "ADS1115 ADC 16 bits (I²C)"),
    ("power.ams1117_3v3", "ams1117-3v3", "AMS1117-3.3 线性稳压器", "AMS1117-3.3 線性穩壓器", "AMS1117-3.3 LDO Regulator", "AMS1117-3.3 LDO レギュレータ", "AMS1117-3.3 LDO 레귤레이터", "AMS1117-3.3 LDO-Spannungsregler", "AMS1117-3.3 Régulateur LDO", "AMS1117-3.3 Regulador LDO"),
    ("interface.at24c256", "at24c256", "AT24C256 I²C 存储器", "AT24C256 I²C 記憶體", "AT24C256 256Kb EEPROM (I²C)", "AT24C256 256Kb EEPROM (I²C)", "AT24C256 256Kb EEPROM (I²C)", "AT24C256 256Kb EEPROM (I²C)", "AT24C256 EEPROM 256Kb (I²C)", "AT24C256 EEPROM 256Kb (I²C)"),
    ("power.battery", "battery", "锂电池 (3.7V / 18650)", "鋰電池 (3.7V / 18650)", "Li-Ion Battery (3.7V)", "リチウムイオン電池 (3.7V)", "리튬이온 배터리 (3.7V)", "Li-Ion-Akku (3,7V)", "Batterie Li-Ion (3,7V)", "Batería Li-Ion (3,7V)"),
    ("sensor.bh1750", "bh1750", "BH1750 光照强度传感器", "BH1750 光照強度感測器", "BH1750 Light Sensor (I²C)", "BH1750 照度センサー (I²C)", "BH1750 조도 센서 (I²C)", "BH1750 Lichtsensor (I²C)", "BH1750 Capteur de lumière (I²C)", "BH1750 Sensor de luz (I²C)"),
    ("sensor.bmp280", "bmp280", "BMP280 气压温度传感器", "BMP280 氣壓溫度感測器", "BMP280 Barometer (I²C/SPI)", "BMP280 気圧・温度センサー", "BMP280 기압·온도 센서", "BMP280 Barometer (I²C/SPI)", "BMP280 Baromètre (I²C/SPI)", "BMP280 Barómetro (I²C/SPI)"),
    ("semiconductor.bridge", "bridge-rectifier", "整流桥 (MB10S)", "整流橋 (MB10S)", "Bridge Rectifier (MB10S)", "ブリッジ整流器 (MB10S)", "브리지 정류기 (MB10S)", "Brückengleichrichter (MB10S)", "Pont redresseur (MB10S)", "Puente rectificador (MB10S)"),
    ("audio.buzzer", "buzzer", "有源蜂鸣器 (5V)", "有源蜂鳴器 (5V)", "Active Buzzer (5V)", "アクティブブザー (5V)", "능동 부저 (5V)", "Aktiver Summer (5V)", "Buzzer actif (5V)", "Zumbador activo (5V)"),
    ("instrument.can_sim", "can-sim", "CAN 总线仿真器 (4针)", "CAN 匯流排模擬器 (4針)", "CAN Bus Simulator (4P)", "CAN バスシミュレータ (4ピン)", "CAN 버스 시뮬레이터 (4핀)", "CAN-Bus-Simulator (4-polig)", "Simulateur bus CAN (4 broches)", "Simulador bus CAN (4 pines)"),
    ("passive.capacitor", "capacitor", "电容", "電容", "Capacitor", "コンデンサ", "커패시터", "Kondensator", "Condensateur", "Condensador"),
    ("comms.ch340g", "ch340g", "CH340G USB 转串口芯片", "CH340G USB 轉序列埠晶片", "CH340G USB-to-UART", "CH340G USB-UART 変換 IC", "CH340G USB-UART 변환기", "CH340G USB-UART-Wandler", "CH340G Convertisseur USB-UART", "CH340G Conversor USB a UART"),
    ("comms.cp2102", "cp2102", "CP2102 USB 转串口芯片", "CP2102 USB 轉序列埠晶片", "CP2102 USB-to-UART", "CP2102 USB-UART 変換 IC", "CP2102 USB-UART 변환기", "CP2102 USB-UART-Wandler", "CP2102 Convertisseur USB-UART", "CP2102 Conversor USB a UART"),
    ("passive.crystal", "crystal", "晶振", "石英晶振", "Crystal Oscillator", "水晶発振子", "수정 발진자", "Schwingquarz", "Oscillateur à quartz", "Oscilador de cristal"),
    ("passive.dc_source", "dc-source", "直流电压源", "直流電壓源", "DC Voltage Source", "直流電圧源", "직류 전압원", "Gleichspannungsquelle", "Source de tension CC", "Fuente de tensión CC"),
    ("sensor.dht22", "dht22", "DHT22 温湿度传感器", "DHT22 溫濕度感測器", "DHT22 Temp & Humidity", "DHT22 温湿度センサー", "DHT22 온습도 센서", "DHT22 Temp.- & Feuchtesensor", "DHT22 Capteur temp. & humidité", "DHT22 Sensor temp. y humedad"),
    ("semiconductor.diode", "diode", "二极管 / TVS", "二極體 / TVS", "Diode / TVS", "ダイオード / TVS", "다이오드 / TVS", "Diode / TVS", "Diode / TVS", "Diodo / TVS"),
    ("input.dip_4", "dip-switch-4", "4位拨码开关", "4位元指撥開關", "4-Way DIP Switch", "4連ディップスイッチ", "4단 딥 스위치", "4-fach DIP-Schalter", "Interrupteur DIP 4 voies", "Interruptor DIP de 4 vías"),
    ("sensor.ds18b20", "ds18b20", "DS18B20 单总线温度传感器", "DS18B20 單匯流排溫度感測器", "DS18B20 1-Wire Temp", "DS18B20 1-Wire 温度センサー", "DS18B20 1-Wire 온도 센서", "DS18B20 1-Wire-Temperatursensor", "DS18B20 Capteur temp. 1-Wire", "DS18B20 Sensor temp. 1-Wire"),
    ("interface.ds3231", "ds3231", "DS3231 高精度实时时钟", "DS3231 高精度即時時鐘", "DS3231 Precision RTC (I²C)", "DS3231 高精度 RTC (I²C)", "DS3231 정밀 RTC (I²C)", "DS3231 Präzisions-RTC (I²C)", "DS3231 Horloge RTC (I²C)", "DS3231 RTC de precisión (I²C)"),
    ("passive.ferrite_bead", "ferrite-bead", "磁珠", "磁珠", "Ferrite Bead", "フェライトビーズ", "페라이트 비드", "Ferritperle", "Perle de ferrite", "Cuenta de ferrita"),
    ("protection.fuse", "fuse", "保险丝", "保險絲", "Fuse", "ヒューズ", "퓨즈", "Sicherung", "Fusible", "Fusible"),
    ("sensor.hcsr04", "hc-sr04", "HC-SR04 超声波测距模块", "HC-SR04 超音波測距模組", "HC-SR04 Ultrasonic", "HC-SR04 超音波距離センサー", "HC-SR04 초음파 거리 센서", "HC-SR04 Ultraschallsensor", "HC-SR04 Capteur ultrason", "HC-SR04 Sensor ultrasónico"),
    ("comms.hc05", "hc05-bt", "HC-05 蓝牙串口模块", "HC-05 藍牙序列埠模組", "HC-05 Bluetooth SPP", "HC-05 Bluetooth SPP モジュール", "HC-05 블루투스 SPP 모듈", "HC-05 Bluetooth-SPP-Modul", "HC-05 Module Bluetooth SPP", "HC-05 Módulo Bluetooth SPP"),
    ("connector.header_4p", "header-4p", "4针排针 (2.54mm)", "4針排針 (2.54mm)", "Pin Header 1x4 (2.54mm)", "ピンヘッダ 1×4 (2.54mm)", "핀 헤더 1×4 (2.54mm)", "Stiftleiste 1×4 (2,54mm)", "Connecteur mâle 1×4 (2,54mm)", "Conector macho 1×4 (2,54mm)"),
    ("connector.header_8p", "header-8p", "8针排针 (2.54mm)", "8針排針 (2.54mm)", "Pin Header 1x8 (2.54mm)", "ピンヘッダ 1×8 (2.54mm)", "핀 헤더 1×8 (2.54mm)", "Stiftleiste 1×8 (2,54mm)", "Connecteur mâle 1×8 (2,54mm)", "Conector macho 1×8 (2,54mm)"),
    ("instrument.i2c_analyzer", "i2c-analyzer", "I²C 协议分析仪 (3针)", "I²C 協定分析儀 (3針)", "I²C Protocol Analyzer (3P)", "I²C プロトコルアナライザ (3ピン)", "I²C 프로토콜 분석기 (3핀)", "I²C-Protokollanalysator (3-polig)", "Analyseur I²C (3 broches)", "Analizador I²C (3 pines)"),
    ("display.ili9341_spi", "ili9341-spi", "ILI9341 2.8寸 TFT 320×240 (10针 SPI)", "ILI9341 2.8吋 TFT 320×240 (10針 SPI)", "ILI9341 2.8\" TFT 320×240 (10P SPI)", "ILI9341 2.8型 TFT 320×240 (10ピン SPI)", "ILI9341 2.8인치 TFT 320×240 (10핀 SPI)", "ILI9341 2,8\" TFT 320×240 (10P SPI)", "ILI9341 TFT 2,8\" 320×240 (10P SPI)", "ILI9341 TFT 2,8\" 320×240 (10P SPI)"),
    ("passive.inductor", "inductor", "电感", "電感", "Inductor", "インダクタ", "인덕터", "Induktivität", "Inductance", "Inductor"),
    ("audio.inmp441", "inmp441", "INMP441 I²S 数字麦克风 (6针)", "INMP441 I²S 數位麥克風 (6針)", "INMP441 I²S Microphone (6P)", "INMP441 I²S マイク (6ピン)", "INMP441 I²S 마이크 (6핀)", "INMP441 I²S-Mikrofon (6-polig)", "INMP441 Microphone I²S (6 broches)", "INMP441 Micrófono I²S (6 pines)"),
    ("input.joystick", "joystick", "双轴摇杆模块 (XY+SW)", "雙軸搖桿模組 (XY+SW)", "2-Axis Analog Joystick", "2軸アナログジョイスティック", "2축 아날로그 조이스틱", "2-Achsen-Analog-Joystick", "Joystick analogique 2 axes", "Joystick analógico de 2 ejes"),
    ("input.keypad_4x4", "keypad-4x4", "4×4 矩阵键盘 (8针)", "4×4 矩陣鍵盤 (8針)", "4×4 Matrix Keypad (8P)", "4×4 マトリクスキーパッド (8ピン)", "4×4 매트릭스 키패드 (8핀)", "4×4 Matrix-Tastatur (8-polig)", "Clavier matriciel 4×4 (8 broches)", "Teclado matricial 4×4 (8 pines)"),
    ("interface.l298n", "l298n", "L298N 双路直流电机驱动", "L298N 雙路直流馬達驅動", "L298N Dual H-Bridge Driver", "L298N デュアル Hブリッジドライバ", "L298N 듀얼 H-브리지 드라이버", "L298N Dual-H-Brücken-Treiber", "L298N Double pont en H", "L298N Controlador puente H dual"),
    ("display.lcd1602", "lcd1602", "LCD1602 字符液晶屏 (I²C)", "LCD1602 字元液晶螢幕 (I²C)", "LCD1602 16x2 (I²C)", "LCD1602 16×2 キャラクタ液晶 (I²C)", "LCD1602 16×2 캐릭터 LCD (I²C)", "LCD1602 16×2 Zeichen-LCD (I²C)", "LCD1602 Afficheur 16×2 (I²C)", "LCD1602 Pantalla 16×2 (I²C)"),
    ("sensor.ldr", "ldr", "光敏电阻 (LDR)", "光敏電阻 (LDR)", "Photoresistor (LDR)", "フォトレジスタ (LDR)", "광저항 (LDR)", "Fotowiderstand (LDR)", "Photorésistance (LDR)", "Fotorresistencia (LDR)"),
    ("indicator.led", "led", "发光二极管 (LED)", "發光二極體 (LED)", "LED", "発光ダイオード (LED)", "발광 다이오드 (LED)", "Leuchtdiode (LED)", "Diode électroluminescente (LED)", "Diodo emisor de luz (LED)"),
    ("interface.lm358", "lm358", "LM358 双运算放大器", "LM358 雙運算放大器", "LM358 Dual Op-Amp", "LM358 デュアルオペアンプ", "LM358 듀얼 연산 증폭기", "LM358 Zweifach-Operationsverstärker", "LM358 Double ampli-op", "LM358 Amplificador operacional dual"),
    ("power.lm7805", "lm7805", "LM7805 5V 稳压芯片", "LM7805 5V 穩壓晶片", "LM7805 5V Linear Regulator", "LM7805 5V リニアレギュレータ", "LM7805 5V 리니어 레귤레이터", "LM7805 5V-Linearregler", "LM7805 Régulateur linéaire 5V", "LM7805 Regulador lineal 5V"),
    ("instrument.logic_analyzer", "logic-analyzer", "8通道逻辑分析仪", "8通道邏輯分析儀", "8-Ch Logic Analyzer", "8ch ロジックアナライザ", "8채널 로직 분석기", "8-Kanal-Logikanalysator", "Analyseur logique 8 canaux", "Analizador lógico de 8 canales"),
    ("comms.max485", "max485", "MAX485 RS-485 收发器", "MAX485 RS-485 收發器", "MAX485 RS-485 Transceiver", "MAX485 RS-485 トランシーバ", "MAX485 RS-485 트랜시버", "MAX485 RS-485-Transceiver", "MAX485 Émetteur-récepteur RS-485", "MAX485 Transceptor RS-485"),
    ("audio.max98357a", "max98357a", "MAX98357A I²S D类功放 (9针)", "MAX98357A I²S D類功放 (9針)", "MAX98357A I²S Amp (9P)", "MAX98357A I²S D級アンプ (9ピン)", "MAX98357A I²S 클래스-D 앰프 (9핀)", "MAX98357A I²S-Klasse-D-Verstärker (9P)", "MAX98357A Ampli I²S classe D (9P)", "MAX98357A Amplificador I²S clase D (9P)"),
    ("interface.mcp4725", "mcp4725", "MCP4725 12位 DAC 模块", "MCP4725 12位元 DAC 模組", "MCP4725 12-Bit DAC (I²C)", "MCP4725 12ビット DAC (I²C)", "MCP4725 12비트 DAC (I²C)", "MCP4725 12-Bit-DAC (I²C)", "MCP4725 CNA 12 bits (I²C)", "MCP4725 DAC 12 bits (I²C)"),
    ("semiconductor.mosfet_n", "mosfet-n", "N沟道 MOSFET", "N 通道 MOSFET", "N-MOSFET (2N7002/AO3400)", "Nチャネル MOSFET", "N채널 MOSFET", "N-Kanal-MOSFET", "MOSFET canal N", "MOSFET canal N"),
    ("semiconductor.mosfet_p", "mosfet-p", "P 沟道 MOSFET (AO3401)", "P 通道 MOSFET (AO3401)", "P-Channel MOSFET (AO3401)", "Pチャネル MOSFET (AO3401)", "P채널 MOSFET (AO3401)", "P-Kanal-MOSFET (AO3401)", "MOSFET canal P (AO3401)", "MOSFET canal P (AO3401)"),
    ("sensor.mpu6050", "mpu6050", "MPU6050 六轴陀螺仪加速度计", "MPU6050 六軸陀螺儀加速度計", "MPU6050 6-Axis IMU", "MPU6050 6軸 IMU センサー", "MPU6050 6축 IMU 센서", "MPU6050 6-Achsen-IMU", "MPU6050 Centrale inertielle 6 axes", "MPU6050 IMU de 6 ejes"),
    ("sensor.mq2", "mq2-gas", "MQ-2 烟雾可燃气体传感器", "MQ-2 煙霧可燃氣體感測器", "MQ-2 Smoke & Gas Sensor", "MQ-2 煙・ガスセンサー", "MQ-2 연기·가스 센서", "MQ-2 Rauch- & Gassensor", "MQ-2 Capteur fumée & gaz", "MQ-2 Sensor de humo y gas"),
    ("power.mt3608", "mt3608", "MT3608 升压模块", "MT3608 升壓模組", "MT3608 DC-DC Boost", "MT3608 昇圧 DC-DC コンバータ", "MT3608 승압 DC-DC 컨버터", "MT3608 Aufwärtswandler", "MT3608 Convertisseur élévateur", "MT3608 Elevador DC-DC"),
    ("instrument.multimeter", "multimeter", "数字万用表 (DMM)", "數位萬用電錶 (DMM)", "Digital Multimeter", "デジタルマルチメータ (DMM)", "디지털 멀티미터 (DMM)", "Digitalmultimeter (DMM)", "Multimètre numérique (DMM)", "Multímetro digital (DMM)"),
    ("interface.ne555", "ne555", "NE555 经典定时器", "NE555 經典定時器", "NE555 Precision Timer", "NE555 タイマー IC", "NE555 타이머 IC", "NE555 Präzisions-Timer", "NE555 Temporisateur de précision", "NE555 Temporizador de precisión"),
    ("semiconductor.npn_bjt", "npn-bjt", "NPN 三极管 (S8050)", "NPN 電晶體 (S8050)", "NPN BJT (S8050)", "NPN トランジスタ (S8050)", "NPN 트랜지스터 (S8050)", "NPN-Transistor (S8050)", "Transistor NPN (S8050)", "Transistor NPN (S8050)"),
    ("sensor.ntc", "ntc-thermistor", "NTC 热敏电阻 (10k)", "NTC 熱敏電阻 (10k)", "NTC Thermistor (10k)", "NTC サーミスタ (10k)", "NTC 서미스터 (10k)", "NTC-Thermistor (10k)", "Thermistance CTN (10k)", "Termistor NTC (10k)"),
    ("instrument.oscilloscope", "oscilloscope", "虚拟四通道示波器 (5针)", "虛擬四通道示波器 (5針)", "4-Ch Virtual Oscilloscope (5P)", "4ch 仮想オシロスコープ (5ピン)", "4채널 가상 오실로스코프 (5핀)", "4-Kanal-Oszilloskop (5-polig)", "Oscilloscope virtuel 4 voies (5P)", "Osciloscopio virtual 4 canales (5P)"),
    ("sensor.ov2640", "ov2640", "OV2640 摄像头模组 (DVP 8位)", "OV2640 攝影機模組 (DVP 8位元)", "OV2640 DVP Camera (18P)", "OV2640 DVP カメラモジュール (18ピン)", "OV2640 DVP 카메라 모듈 (18핀)", "OV2640 DVP-Kameramodul (18-polig)", "OV2640 Caméra DVP (18 broches)", "OV2640 Cámara DVP (18 pines)"),
    ("isolation.pc817", "pc817", "PC817 光耦隔离器 (4针)", "PC817 光耦隔離器 (4針)", "PC817 Optocoupler (4P)", "PC817 フォトカプラ (4ピン)", "PC817 포토커플러 (4핀)", "PC817 Optokoppler (4-polig)", "PC817 Optocoupleur (4 broches)", "PC817 Optoacoplador (4 pines)"),
    ("io.pcf8574", "pcf8574", "PCF8574 I²C 扩展芯片 (16针)", "PCF8574 I²C 擴充晶片 (16針)", "PCF8574 I²C Expander (16P)", "PCF8574 I²C I/O エキスパンダ (16ピン)", "PCF8574 I²C 확장기 (16핀)", "PCF8574 I²C-Port-Expander (16P)", "PCF8574 Extension I/O I²C (16P)", "PCF8574 Expansor E/S I²C (16P)"),
    ("semiconductor.pnp_bjt", "pnp-bjt", "PNP 三极管 (S8550)", "PNP 電晶體 (S8550)", "PNP Transistor (S8550)", "PNP トランジスタ (S8550)", "PNP 트랜지스터 (S8550)", "PNP-Transistor (S8550)", "Transistor PNP (S8550)", "Transistor PNP (S8550)"),
    ("passive.potentiometer", "potentiometer", "电位器", "電位器", "Potentiometer", "ポテンショメータ", "가변저항 (포텐쇼미터)", "Potentiometer", "Potentiomètre", "Potenciómetro"),
    ("indicator.push_button", "push-button", "轻触按键", "輕觸按鍵", "Push Button", "プッシュボタン", "푸시 버튼", "Drucktaster", "Bouton-poussoir", "Pulsador"),
    ("rf.rc522", "rc522", "RFID RC522 读卡器 (8针 SPI)", "RFID RC522 讀卡機 (8針 SPI)", "RFID RC522 (8P SPI)", "RFID RC522 リーダ (8ピン SPI)", "RFID RC522 리더기 (8핀 SPI)", "RFID RC522 Lesegerät (8P SPI)", "Lecteur RFID RC522 (8P SPI)", "Lector RFID RC522 (8P SPI)"),
    ("actuator.relay_5v", "relay-5v", "5V 电磁继电器 (5针 10A)", "5V 電磁繼電器 (5針 10A)", "5V Relay (SPDT 10A)", "5V リレー (SPDT 10A)", "5V 릴레이 (SPDT 10A)", "5V-Relais (Wechsler 10A)", "Relais 5V (SPDT 10A)", "Relé 5V (SPDT 10A)"),
    ("passive.resistor", "resistor", "电阻", "電阻", "Resistor", "抵抗", "저항", "Widerstand", "Résistance", "Resistencia"),
    ("indicator.rgb_led", "rgb-led", "全彩 RGB LED (共阴)", "全彩 RGB LED (共陰)", "RGB LED (Common Cathode)", "フルカラー RGB LED (カソードコモン)", "RGB LED (공통 음극)", "RGB-LED (gemeinsame Kathode)", "LED RVB (cathode commune)", "LED RGB (cátodo común)"),
    ("input.rotary_encoder", "rotary-encoder", "EC11 旋转编码器", "EC11 旋轉編碼器", "EC11 Rotary Encoder", "EC11 ロータリーエンコーダ", "EC11 로터리 엔코더", "EC11 Drehgeber", "Encodeur rotatif EC11", "Codificador rotatorio EC11"),
    ("instrument.rs232_sim", "rs232-sim", "RS-232 串口仿真器 (5针)", "RS-232 序列埠模擬器 (5針)", "RS-232 Serial Simulator (5P)", "RS-232 シリアルシミュレータ (5ピン)", "RS-232 시리얼 시뮬레이터 (5핀)", "RS-232-Seriellsimulator (5-polig)", "Simulateur série RS-232 (5P)", "Simulador serie RS-232 (5P)"),
    ("instrument.rs485_sim", "rs485-sim", "RS-485 总线仿真器 (6针)", "RS-485 匯流排模擬器 (6針)", "RS-485 Bus Simulator (6P)", "RS-485 バスシミュレータ (6ピン)", "RS-485 버스 시뮬레이터 (6핀)", "RS-485-Bus-Simulator (6-polig)", "Simulateur bus RS-485 (6P)", "Simulador bus RS-485 (6P)"),
    ("semiconductor.schottky", "schottky-diode", "肖特基二极管 (SS34)", "蕭特基二極體 (SS34)", "Schottky Diode (SS34)", "ショットキーダイオード (SS34)", "쇼트키 다이오드 (SS34)", "Schottky-Diode (SS34)", "Diode Schottky (SS34)", "Diodo Schottky (SS34)"),
    ("connector.sd_card", "sd-card", "MicroSD 卡槽 (SPI)", "MicroSD 卡槽 (SPI)", "MicroSD Card Slot (SPI)", "MicroSD カードスロット (SPI)", "MicroSD 카드 슬롯 (SPI)", "MicroSD-Kartensteckplatz (SPI)", "Lecteur carte MicroSD (SPI)", "Ranura MicroSD (SPI)"),
    ("display.seg7", "seg7-display", "七段数码管 (共阴)", "七段顯示器 (共陰)", "7-Segment LED Display", "7セグメント LED 表示器", "7세그먼트 LED 표시기", "7-Segment-LED-Anzeige", "Afficheur 7 segments LED", "Display LED 7 segmentos"),
    ("instrument.signal_gen", "signal-gen", "函数信号发生器", "函數訊號產生器", "Function Signal Generator", "ファンクションジェネレータ", "함수 신호 발생기", "Funktionsgenerator", "Générateur de fonctions", "Generador de funciones"),
    ("comms.sim800l", "sim800l", "SIM800L GSM/GPRS 通信模块", "SIM800L GSM/GPRS 通訊模組", "SIM800L GSM/GPRS Module", "SIM800L GSM/GPRS モジュール", "SIM800L GSM/GPRS 모듈", "SIM800L GSM/GPRS-Modul", "SIM800L Module GSM/GPRS", "SIM800L Módulo GSM/GPRS"),
    ("actuator.solenoid_lock", "solenoid-lock", "12V 电磁锁", "12V 電磁鎖", "12V Solenoid Lock", "12V ソレノイドロック", "12V 솔레노이드 잠금장치", "12V-Magnetschloss", "Serrure solénoïde 12V", "Cerradura solenoide 12V"),
    ("audio.speaker", "speaker", "扬声器 (8Ω/3W)", "揚聲器 (8Ω/3W)", "Speaker (8Ω/3W)", "スピーカー (8Ω/3W)", "스피커 (8Ω/3W)", "Lautsprecher (8Ω/3W)", "Haut-parleur (8Ω/3W)", "Altavoz (8Ω/3W)"),
    ("instrument.spi_analyzer", "spi-analyzer", "SPI 协议分析仪 (5针)", "SPI 協定分析儀 (5針)", "SPI Protocol Analyzer (5P)", "SPI プロトコルアナライザ (5ピン)", "SPI 프로토콜 분석기 (5핀)", "SPI-Protokollanalysator (5-polig)", "Analyseur SPI (5 broches)", "Analizador SPI (5 pines)"),
    ("display.ssd1306_spi", "ssd1306-spi", "SSD1306 OLED 128×64 (7针 SPI)", "SSD1306 OLED 128×64 (7針 SPI)", "SSD1306 OLED 128x64 (7P SPI)", "SSD1306 OLED 128×64 (7ピン SPI)", "SSD1306 OLED 128×64 (7핀 SPI)", "SSD1306 OLED 128×64 (7P SPI)", "SSD1306 OLED 128×64 (7P SPI)", "SSD1306 OLED 128×64 (7P SPI)"),
    ("display.ssd1306", "ssd1306", "SSD1306 OLED 128×64 (4针 I²C)", "SSD1306 OLED 128×64 (4針 I²C)", "SSD1306 OLED 128x64 (4P I2C)", "SSD1306 OLED 128×64 (4ピン I²C)", "SSD1306 OLED 128×64 (4핀 I²C)", "SSD1306 OLED 128×64 (4P I²C)", "SSD1306 OLED 128×64 (4P I²C)", "SSD1306 OLED 128×64 (4P I²C)"),
    ("display.st7789_spi", "st7789-spi", "ST7789 TFT 240×240 (8针 SPI)", "ST7789 TFT 240×240 (8針 SPI)", "ST7789 TFT 240x240 (8P SPI)", "ST7789 TFT 240×240 (8ピン SPI)", "ST7789 TFT 240×240 (8핀 SPI)", "ST7789 TFT 240×240 (8P SPI)", "ST7789 TFT 240×240 (8P SPI)", "ST7789 TFT 240×240 (8P SPI)"),
    ("connector.swd", "swd-debug", "SWD 调试下载接口 (4P)", "SWD 除錯下載介面 (4P)", "SWD Debug Header (4P)", "SWD デバッグヘッダ (4ピン)", "SWD 디버그 헤더 (4핀)", "SWD-Debug-Header (4-polig)", "Connecteur debug SWD (4P)", "Conector depuración SWD (4P)"),
    ("comms.sx1278", "sx1278-lora", "SX1278 LoRa 无线模块 (433MHz)", "SX1278 LoRa 無線模組 (433MHz)", "SX1278 LoRa 433MHz", "SX1278 LoRa 無線モジュール (433MHz)", "SX1278 LoRa 무선 모듈 (433MHz)", "SX1278 LoRa-Funkmodul (433MHz)", "SX1278 Module LoRa (433MHz)", "SX1278 Módulo LoRa (433MHz)"),
    ("connector.terminal_2p", "terminal-2p", "2P 接线端子 (KF301)", "2P 接線端子 (KF301)", "Screw Terminal 2P", "2P ネジ式端子台", "2P 스크류 터미널", "2P-Schraubklemme", "Bornier à vis 2P", "Bornera de tornillo 2P"),
    ("comms.tja1050", "tja1050", "TJA1050 CAN 总线收发器", "TJA1050 CAN 匯流排收發器", "TJA1050 CAN Transceiver", "TJA1050 CAN トランシーバ", "TJA1050 CAN 트랜시버", "TJA1050 CAN-Transceiver", "TJA1050 Émetteur-récepteur CAN", "TJA1050 Transceptor CAN"),
    ("input.toggle_switch", "toggle-switch", "拨动开关 (SPDT)", "撥動開關 (SPDT)", "SPDT Toggle Switch", "トグルスイッチ (SPDT)", "토글 스위치 (SPDT)", "Kippschalter (SPDT)", "Interrupteur à levier (SPDT)", "Interruptor de palanca (SPDT)"),
    ("power.tp4056", "tp4056", "TP4056 锂电池充电管理", "TP4056 鋰電池充電管理", "TP4056 Li-Ion Charger", "TP4056 リチウム電池充電器 IC", "TP4056 리튬 배터리 충전 IC", "TP4056 Li-Ion-Laderegler", "TP4056 Chargeur Li-Ion", "TP4056 Cargador Li-Ion"),
    ("power.tps563201", "tps563201", "TPS563201 同步降压 (5V→3.3V)", "TPS563201 同步降壓 (5V→3.3V)", "TPS563201 Buck (5V→3.3V)", "TPS563201 降圧 DC-DC (5V→3.3V)", "TPS563201 벅 컨버터 (5V→3.3V)", "TPS563201 Abwärtswandler (5V→3,3V)", "TPS563201 Convertisseur Buck (5V→3,3V)", "TPS563201 Reductor Buck (5V→3,3V)"),
    ("instrument.uart_sim", "uart-sim", "UART 串口仿真器 (4针)", "UART 序列埠模擬器 (4針)", "UART Serial Simulator (4P)", "UART シリアルシミュレータ (4ピン)", "UART 시리얼 시뮬레이터 (4핀)", "UART-Seriellsimulator (4-polig)", "Simulateur série UART (4P)", "Simulador serie UART (4P)"),
    ("interface.uln2003", "uln2003", "ULN2003 达林顿驱动阵列", "ULN2003 達林頓驅動陣列", "ULN2003 7-Ch Darlington", "ULN2003 ダーリントンアレイ", "ULN2003 달링턴 드라이버 어레이", "ULN2003 7-fach Darlington-Array", "ULN2003 Réseau Darlington 7 canaux", "ULN2003 Matriz Darlington 7 canales"),
    ("connector.usb_c", "usb-c", "USB Type-C 接口", "USB Type-C 介面", "USB Type-C Receptacle", "USB Type-C コネクタ", "USB Type-C 커넥터", "USB Type-C-Buchse", "Connecteur USB Type-C", "Conector USB Tipo-C"),
    ("interface.w25q128", "w25q128", "W25Q128 16MB SPI Flash", "W25Q128 16MB SPI Flash", "W25Q128 16MB SPI Flash", "W25Q128 16MB SPI フラッシュ", "W25Q128 16MB SPI 플래시", "W25Q128 16MB SPI-Flash", "W25Q128 Mémoire Flash SPI 16 Mo", "W25Q128 Memoria Flash SPI 16 MB"),
    ("comms.w5500", "w5500", "W5500 以太网控制器 (SPI)", "W5500 乙太網路控制器 (SPI)", "W5500 Ethernet (SPI)", "W5500 イーサネット (SPI)", "W5500 이더넷 컨트롤러 (SPI)", "W5500 Ethernet-Controller (SPI)", "W5500 Contrôleur Ethernet (SPI)", "W5500 Controlador Ethernet (SPI)"),
    ("indicator.ws2812b", "ws2812b", "WS2812B RGB 状态灯 (4针)", "WS2812B RGB 狀態燈 (4針)", "WS2812B RGB LED (4P)", "WS2812B RGB LED (4ピン)", "WS2812B RGB LED (4핀)", "WS2812B RGB-LED (4-polig)", "WS2812B LED RVB (4 broches)", "WS2812B LED RGB (4 pines)"),
    ("semiconductor.zener", "zener-diode", "稳压二极管 (Zener)", "稽納二極體 (Zener)", "Zener Diode (5.1V)", "ツェナーダイオード (5.1V)", "제너 다이오드 (5.1V)", "Zener-Diode (5,1V)", "Diode Zener (5,1V)", "Diodo Zener (5,1V)"),
    // ── 内置 14 款 MCU + 通用 mcu + WASM 示例插件 ──────────────────────
    ("mcu", "mcu", "微控制器 (MCU)", "微控制器 (MCU)", "MCU", "マイコン (MCU)", "마이크로컨트롤러 (MCU)", "Mikrocontroller (MCU)", "Microcontrôleur (MCU)", "Microcontrolador (MCU)"),
    ("st.stm32f103c8t6", "mcu.stm32f103c8t6", "STM32F103C8T6 微控制器", "STM32F103C8T6 微控制器", "STM32F103C8T6 MCU", "STM32F103C8T6 マイコン", "STM32F103C8T6 마이크로컨트롤러", "STM32F103C8T6 Mikrocontroller", "STM32F103C8T6 Microcontrôleur", "STM32F103C8T6 Microcontrolador"),
    ("microchip.atmega328p", "mcu.atmega328p", "ATmega328P 微控制器", "ATmega328P 微控制器", "ATmega328P MCU", "ATmega328P マイコン", "ATmega328P 마이크로컨트롤러", "ATmega328P Mikrocontroller", "ATmega328P Microcontrôleur", "ATmega328P Microcontrolador"),
    ("stc.stc8h8k64u", "mcu.stc8h8k64u", "STC8H8K64U 微控制器", "STC8H8K64U 微控制器", "STC8H8K64U MCU", "STC8H8K64U マイコン", "STC8H8K64U 마이크로컨트롤러", "STC8H8K64U Mikrocontroller", "STC8H8K64U Microcontrôleur", "STC8H8K64U Microcontrolador"),
    ("espressif.esp32s3", "mcu.esp32s3", "ESP32-S3 微控制器", "ESP32-S3 微控制器", "ESP32-S3 MCU", "ESP32-S3 マイコン", "ESP32-S3 마이크로컨트롤러", "ESP32-S3 Mikrocontroller", "ESP32-S3 Microcontrôleur", "ESP32-S3 Microcontrolador"),
    ("st.stm32f407vet6", "mcu.stm32f407vet6", "STM32F407VET6 微控制器", "STM32F407VET6 微控制器", "STM32F407VET6 MCU", "STM32F407VET6 マイコン", "STM32F407VET6 마이크로컨트롤러", "STM32F407VET6 Mikrocontroller", "STM32F407VET6 Microcontrôleur", "STM32F407VET6 Microcontrolador"),
    ("st.stm32h743vit6", "mcu.stm32h743vit6", "STM32H743VIT6 微控制器", "STM32H743VIT6 微控制器", "STM32H743VIT6 MCU", "STM32H743VIT6 マイコン", "STM32H743VIT6 마이크로컨트롤러", "STM32H743VIT6 Mikrocontroller", "STM32H743VIT6 Microcontrôleur", "STM32H743VIT6 Microcontrolador"),
    ("st.stm32g030f6p6", "mcu.stm32g030f6p6", "STM32G030F6P6 微控制器", "STM32G030F6P6 微控制器", "STM32G030F6P6 MCU", "STM32G030F6P6 マイコン", "STM32G030F6P6 마이크로컨트롤러", "STM32G030F6P6 Mikrocontroller", "STM32G030F6P6 Microcontrôleur", "STM32G030F6P6 Microcontrolador"),
    ("espressif.esp32c3", "mcu.esp32c3", "ESP32-C3 微控制器", "ESP32-C3 微控制器", "ESP32-C3 MCU", "ESP32-C3 マイコン", "ESP32-C3 마이크로컨트롤러", "ESP32-C3 Mikrocontroller", "ESP32-C3 Microcontrôleur", "ESP32-C3 Microcontrolador"),
    ("espressif.esp8266_12f", "mcu.esp8266", "ESP8266-12F 微控制器", "ESP8266-12F 微控制器", "ESP8266-12F MCU", "ESP8266-12F マイコン", "ESP8266-12F 마이크로컨트롤러", "ESP8266-12F Mikrocontroller", "ESP8266-12F Microcontrôleur", "ESP8266-12F Microcontrolador"),
    ("raspberrypi.rp2040", "mcu.rp2040", "RP2040 微控制器", "RP2040 微控制器", "RP2040 MCU", "RP2040 マイコン", "RP2040 마이크로컨트롤러", "RP2040 Mikrocontroller", "RP2040 Microcontrôleur", "RP2040 Microcontrolador"),
    ("nordic.nrf52840", "mcu.nrf52840", "nRF52840 微控制器", "nRF52840 微控制器", "nRF52840 MCU", "nRF52840 マイコン", "nRF52840 마이크로컨트롤러", "nRF52840 Mikrocontroller", "nRF52840 Microcontrôleur", "nRF52840 Microcontrolador"),
    ("gigadevice.gd32f103c8t6", "mcu.gd32f103c8t6", "GD32F103C8T6 微控制器", "GD32F103C8T6 微控制器", "GD32F103C8T6 MCU", "GD32F103C8T6 マイコン", "GD32F103C8T6 마이크로컨트롤러", "GD32F103C8T6 Mikrocontroller", "GD32F103C8T6 Microcontrôleur", "GD32F103C8T6 Microcontrolador"),
    ("wch.ch32v307vct6", "mcu.ch32v307vct6", "CH32V307VCT6 微控制器", "CH32V307VCT6 微控制器", "CH32V307VCT6 MCU", "CH32V307VCT6 マイコン", "CH32V307VCT6 마이크로컨트롤러", "CH32V307VCT6 Mikrocontroller", "CH32V307VCT6 Microcontrôleur", "CH32V307VCT6 Microcontrolador"),
    ("microchip.attiny85", "mcu.attiny85", "ATtiny85 微控制器", "ATtiny85 微控制器", "ATtiny85 MCU", "ATtiny85 マイコン", "ATtiny85 마이크로컨트롤러", "ATtiny85 Mikrocontroller", "ATtiny85 Microcontrôleur", "ATtiny85 Microcontrolador"),
    ("plugin.wasm_comparator", "wasm-plugin-template", "WASM 电压比较器", "WASM 電壓比較器", "WASM Voltage Comparator", "WASM 電圧コンパレータ", "WASM 전압 비교기", "WASM-Spannungskomparator", "Comparateur de tension WASM", "Comparador de voltaje WASM"),
    ("plugin.wasm_comparator", "wasm-comparator", "WASM 电压比较器", "WASM 電壓比較器", "WASM Voltage Comparator", "WASM 電圧コンパレータ", "WASM 전압 비교기", "WASM-Spannungskomparator", "Comparateur de tension WASM", "Comparador de voltaje WASM"),
    ("display.ht16k33a", "ht16k33a", "HT16K33A 16×8 LED 点阵驱动", "HT16K33A 16×8 LED 點陣驅動", "HT16K33A 16x8 LED Matrix Driver", "HT16K33A LEDマトリクスドライバ", "HT16K33A LED 매트릭스 드라이버", "HT16K33A LED-Matrixtreiber", "Pilote matrice LED HT16K33A", "Controlador matriz LED HT16K33A"),
    ("power.me6211", "me6211", "ME6211 3.3V 稳压 LDO", "ME6211 3.3V 穩壓 LDO", "ME6211C33 3.3V 500mA LDO", "ME6211 3.3V LDOレギュレータ", "ME6211 3.3V LDO 레귤레이터", "ME6211 3,3V-LDO-Regler", "Régulateur LDO 3,3V ME6211", "Regulador LDO 3.3V ME6211"),
    ("sensor.lsm6ds3tr_c", "lsm6ds3tr-c", "LSM6DS3TR-C 六轴 IMU", "LSM6DS3TR-C 六軸 IMU", "LSM6DS3TR-C 6-Axis IMU", "LSM6DS3TR-C 6軸IMUセンサ", "LSM6DS3TR-C 6축 IMU 센서", "LSM6DS3TR-C 6-Achsen-IMU", "IMU 6 axes LSM6DS3TR-C", "IMU 6 ejes LSM6DS3TR-C"),
    ("protection.ptc_fuse", "ptc-fuse", "自恢复保险丝 (PTC 0.75A)", "自恢復保險絲 (PTC 0.75A)", "PTC Resettable Fuse 0.75A", "PTCリセッタブルヒューズ 0.75A", "PTC 자가복구 퓨즈 0.75A", "PTC-Selbstrückstellende Sicherung", "Fusible réarmable PTC 0,75A", "Fusible rearmable PTC 0.75A"),
    ("wch.ch32v203c8t6", "mcu.ch32v203c8t6", "CH32V203C8T6 微控制器", "CH32V203C8T6 微控制器", "CH32V203C8T6 MCU", "CH32V203C8T6 マイコン", "CH32V203C8T6 마이크로컨트롤러", "CH32V203C8T6 Mikrocontroller", "Microcontrôleur CH32V203C8T6", "Microcontrolador CH32V203C8T6"),
    ("connector.header_2p", "header-2p", "2针单排公针 (1×2)", "2針單排公針 (1×2)", "Pin Header 1x2 (2.54mm)", "ピンヘッダ 1×2 (2.54mm)", "핀 헤더 1×2 (2.54mm)", "Stiftleiste 1×2 (2,54mm)", "Connecteur mâle 1×2", "Conector macho 1×2"),
    ("connector.header_6p", "header-6p", "6针单排公针 (1×6)", "6針單排公針 (1×6)", "Pin Header 1x6 (2.54mm)", "ピンヘッダ 1×6 (2.54mm)", "핀 헤더 1×6 (2.54mm)", "Stiftleiste 1×6 (2,54mm)", "Connecteur mâle 1×6", "Conector macho 1×6"),
    ("connector.header_10p", "header-10p", "10针单排公针 (1×10)", "10針單排公針 (1×10)", "Pin Header 1x10 (2.54mm)", "ピンヘッダ 1×10 (2.54mm)", "핀 헤더 1×10 (2.54mm)", "Stiftleiste 1×10 (2,54mm)", "Connecteur mâle 1×10", "Conector macho 1×10"),
    ("connector.socket_4p", "socket-4p", "4针单排母座 (1×4)", "4針單排母座 (1×4)", "Pin Socket 1x4 Female", "ピンソケット 1×4 (メス)", "핀 소켓 1×4 (암)", "Buchsenleiste 1×4", "Embase femelle 1×4", "Zócalo hembra 1×4"),
    ("connector.socket_8p", "socket-8p", "8针单排母座 (1×8)", "8針單排母座 (1×8)", "Pin Socket 1x8 Female", "ピンソケット 1×8 (メス)", "핀 소켓 1×8 (암)", "Buchsenleiste 1×8", "Embase femelle 1×8", "Zócalo hembra 1×8"),
    ("connector.socket_10p", "socket-10p", "10针单排母座 (1×10)", "10針單排母座 (1×10)", "Pin Socket 1x10 Female", "ピンソケット 1×10 (メス)", "핀 소켓 1×10 (암)", "Buchsenleiste 1×10", "Embase femelle 1×10", "Zócalo hembra 1×10"),
    ("connector.header_2x4", "header-2x4", "2×4 双排公针 (8P)", "2×4 雙排公針 (8P)", "Pin Header 2x4 (8P)", "2列ピンヘッダ 2×4 (8P)", "2열 핀 헤더 2×4 (8P)", "Stiftleiste 2×4 (8P)", "Connecteur mâle 2×4 (8P)", "Conector macho 2×4 (8P)"),
    ("connector.header_2x5", "header-2x5", "2×5 双排公针 (10P JTAG)", "2×5 雙排公針 (10P JTAG)", "Pin Header 2x5 (10P JTAG)", "2列ピンヘッダ 2×5 (10P)", "2열 핀 헤더 2×5 (10P)", "Stiftleiste 2×5 (10P)", "Connecteur mâle 2×5 (10P)", "Conector macho 2×5 (10P)"),
    ("connector.header_2x8", "header-2x8", "2×8 双排公针 (16P)", "2×8 雙排公針 (16P)", "Pin Header 2x8 (16P)", "2列ピンヘッダ 2×8 (16P)", "2열 핀 헤더 2×8 (16P)", "Stiftleiste 2×8 (16P)", "Connecteur mâle 2×8 (16P)", "Conector macho 2×8 (16P)"),
    ("connector.header_2x20", "header-2x20", "2×20 双排公针 (40P 扩展排插)", "2×20 雙排公針 (40P 擴充排插)", "Pin Header 2x20 (40P)", "2列ピンヘッダ 2×20 (40P)", "2열 핀 헤더 2×20 (40P)", "Stiftleiste 2×20 (40P)", "Connecteur mâle 2×20 (40P)", "Conector macho 2×20 (40P)"),
    ("connector.fpc_6p", "fpc-6p", "FPC 软排线座 (6P 0.5mm)", "FPC 軟排線座 (6P 0.5mm)", "FPC/FFC ZIF 6P (0.5mm)", "FPC コネクタ 6P (0.5mm)", "FPC 커넥터 6P (0.5mm)", "FPC-Verbinder 6P (0,5mm)", "Connecteur FPC 6P (0,5mm)", "Conector FPC 6P (0.5mm)"),
    ("connector.fpc_12p", "fpc-12p", "FPC 软排线座 (12P 0.5mm)", "FPC 軟排線座 (12P 0.5mm)", "FPC/FFC ZIF 12P (0.5mm)", "FPC コネクタ 12P (0.5mm)", "FPC 커넥터 12P (0.5mm)", "FPC-Verbinder 12P (0,5mm)", "Connecteur FPC 12P (0,5mm)", "Conector FPC 12P (0.5mm)"),
    ("connector.fpc_24p", "fpc-24p", "FPC 软排线座 (24P 摄像头/屏)", "FPC 軟排線座 (24P 鏡頭/螢幕)", "FPC/FFC ZIF 24P (0.5mm)", "FPC コネクタ 24P (0.5mm)", "FPC 커넥터 24P (0.5mm)", "FPC-Verbinder 24P (0,5mm)", "Connecteur FPC 24P (0,5mm)", "Conector FPC 24P (0.5mm)"),
    ("connector.fpc_40p", "fpc-40p", "FPC 软排线座 (40P RGB 屏)", "FPC 軟排線座 (40P RGB 螢幕)", "FPC/FFC ZIF 40P (0.5mm)", "FPC コネクタ 40P (0.5mm)", "FPC 커넥터 40P (0.5mm)", "FPC-Verbinder 40P (0,5mm)", "Connecteur FPC 40P (0,5mm)", "Conector FPC 40P (0.5mm)"),
    ("connector.jst_ph_2p", "jst-ph-2p", "JST-PH 2P 插座 (2.0mm 电源)", "JST-PH 2P 插座 (2.0mm 電源)", "JST-PH 2P Socket (2.0mm)", "JST-PH 2P コネクタ (2.0mm)", "JST-PH 2P 소켓 (2.0mm)", "JST-PH 2P Buchse (2,0mm)", "Connecteur JST-PH 2P", "Conector JST-PH 2P"),
    ("connector.jst_ph_4p", "jst-ph-4p", "JST-PH 4P 插座 (2.0mm I²C/UART)", "JST-PH 4P 插座 (2.0mm I²C/UART)", "JST-PH 4P Socket (2.0mm)", "JST-PH 4P コネクタ (2.0mm)", "JST-PH 4P 소켓 (2.0mm)", "JST-PH 4P Buchse (2,0mm)", "Connecteur JST-PH 4P", "Conector JST-PH 4P"),
    ("connector.terminal_4p", "terminal-4p", "4P 接线端子 (KF301)", "4P 接線端子 (KF301)", "Screw Terminal 4P (KF301)", "4P 端子台 (KF301)", "4P 스크류 터미널 (KF301)", "4P Schraubklemme (KF301)", "Bornier à vis 4P (KF301)", "Bornera 4P (KF301)"),
    ("connector.dc_jack_5521", "dc-jack-5521", "DC-005 电源母座 (5.5×2.1mm)", "DC-005 電源母座 (5.5×2.1mm)", "DC Power Jack 5.5x2.1mm", "DCジャック 5.5×2.1mm", "DC 전원 잭 5.5×2.1mm", "DC-Hohlbuchse 5,5×2,1mm", "Prise DC 5,5×2,1mm", "Conector DC 5.5×2.1mm"),
    ("power.gnd", "power-gnd", "GND 接地符号", "GND 接地符號", "GND Power Symbol", "GND グラウンド記号", "GND 접지 기호", "GND-Massesymbol", "Symbole masse GND", "Símbolo tierra GND"),
    ("power.v3v3", "power-3v3", "+3.3V 电源符号", "+3.3V 電源符號", "+3.3V Power Rail", "+3.3V 電源記号", "+3.3V 전원 기호", "+3,3V-Stromsymbol", "Symbole alim. +3,3V", "Símbolo alimentación +3.3V"),
    ("power.v5v", "power-5v", "+5V 电源符号", "+5V 電源符號", "+5V Power Rail", "+5V 電源記号", "+5V 전원 기호", "+5V-Stromsymbol", "Symbole alim. +5V", "Símbolo alimentación +5V"),
    ("power.vcc", "power-vcc", "VCC 电源符号", "VCC 電源符號", "VCC Power Rail", "VCC 電源記号", "VCC 전원 기호", "VCC-Stromsymbol", "Symbole alim. VCC", "Símbolo alimentación VCC"),
];

/// 组件名称全 8 语种本地化：覆盖全部 93 个组件包 + 14 个内置 MCU + WASM 示例插件。
pub fn component_name(lang: Lang, key: &str, name_en: &str, name_zh: Option<&str>) -> String {
    if lang == Lang::Zh {
        if let Some(zh) = name_zh.filter(|s| !s.is_empty()) {
            return zh.to_string();
        }
    }
    if let Some(row) = COMPONENT_NAMES.iter().find(|r| r.0 == key || r.1 == key) {
        return match lang {
            Lang::Zh => row.2.to_string(),
            Lang::ZhTw => row.3.to_string(),
            Lang::En => {
                if key == "mcu" {
                    "MCU".to_string()
                } else if !name_en.is_empty() && name_en != key {
                    name_en.to_string()
                } else {
                    row.4.to_string()
                }
            }
            Lang::Ja => row.5.to_string(),
            Lang::Ko => row.6.to_string(),
            Lang::De => row.7.to_string(),
            Lang::Fr => row.8.to_string(),
            Lang::Es => row.9.to_string(),
        };
    }
    if matches!(lang, Lang::Zh | Lang::ZhTw) {
        if let Some(zh) = name_zh.filter(|s| !s.is_empty()) {
            return zh.to_string();
        }
    }
    name_en.to_string()
}

/// 组件参数名称本地化（覆盖全部 8 语种，避免属性栏溢出或显示下划线键名）。
pub fn param_label(lang: Lang, key: &str, fallback_desc: &str) -> String {
    type ParamRow = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str);
    const PARAMS: &[ParamRow] = &[
        ("resistance", "阻值", "阻值", "Resistance", "抵抗値", "저항값", "Widerstand", "Résistance", "Resistencia"),
        ("tolerance_percent", "容差", "容差", "Tolerance", "許容差", "허용 오차", "Toleranz", "Tolérance", "Tolerancia"),
        ("power_rating_w", "额定功率", "額定功率", "Power rating", "定格電力", "정격 전력", "Nennleistung", "Puissance nominale", "Potencia nominal"),
        ("capacitance", "容值", "容值", "Capacitance", "静電容量", "정전 용량", "Kapazität", "Capacité", "Capacitancia"),
        ("esr_ohm", "等效串联电阻", "等效串聯電阻", "ESR", "ESR", "ESR", "ESR", "ESR", "ESR"),
        ("initial_voltage", "初始电压", "初始電壓", "Initial voltage", "初期電圧", "초기 전압", "Anfangsspannung", "Tension initiale", "Tensión inicial"),
        ("voltage", "电压", "電壓", "Voltage", "電圧", "전압", "Tension", "Tension", "Voltaje"),
        ("series_resistance_ohm", "串联内阻", "串聯內阻", "Series resistance", "直列内部抵抗", "직렬 내부 저항", "Serienwiderstand", "Résistance série", "Resistencia en serie"),
        ("forward_voltage_v", "正向压降", "順向壓降", "Forward voltage", "順方向電圧", "순방향 전압", "Durchlassspannung", "Tension directe", "Tensión directa"),
        ("rated_current_a", "额定电流", "額定電流", "Rated current", "定格電流", "정격 전류", "Nennstrom", "Courant nominal", "Corriente nominal"),
        ("on_resistance_ohm", "导通电阻", "導通電阻", "On resistance", "オン抵抗", "켜짐 저항", "Einschaltwiderstand", "Résistance passante", "Resistencia en conducción"),
        ("off_resistance_ohm", "关断电阻", "關斷電阻", "Off resistance", "オフ抵抗", "꺼짐 저항", "Ausschaltwiderstand", "Résistance bloquée", "Resistencia en corte"),
        ("bounce_ms", "抖动时间", "彈跳時間", "Bounce time", "バウンス時間", "바운스 시간", "Prellzeit", "Temps de rebond", "Tiempo de rebote"),
        ("address", "I²C 地址", "I²C 位址", "I²C address", "I²C アドレス", "I²C 주소", "I²C-Adresse", "Adresse I²C", "Dirección I²C"),
        ("width", "宽度", "寬度", "Width", "幅", "너비", "Breite", "Largeur", "Ancho"),
        ("height", "高度", "高度", "Height", "高さ", "높이", "Höhe", "Hauteur", "Alto"),
    ];
    if let Some(row) = PARAMS.iter().find(|r| r.0 == key) {
        return match lang {
            Lang::Zh => row.1.into(),
            Lang::ZhTw => row.2.into(),
            Lang::En => row.3.into(),
            Lang::Ja => row.4.into(),
            Lang::Ko => row.5.into(),
            Lang::De => row.6.into(),
            Lang::Fr => row.7.into(),
            Lang::Es => row.8.into(),
        };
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
    match (lang, pin_id) {
        (Lang::Zh, "pos") => "pos（正极）".into(),
        (Lang::ZhTw, "pos") => "pos（正極）".into(),
        (Lang::Zh, "neg") => "neg（负极）".into(),
        (Lang::ZhTw, "neg") => "neg（負極）".into(),
        (Lang::Zh, "anode") => "anode（阳极）".into(),
        (Lang::ZhTw, "anode") => "anode（陽極）".into(),
        (Lang::Zh, "cathode") => "cathode（阴极）".into(),
        (Lang::ZhTw, "cathode") => "cathode（陰極）".into(),
        _ => pin_id.to_string(),
    }
}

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
    // 7) Smart Circuit Lint: "I²C 网络 {name} 缺少上拉电阻"
    if let Some(net) = text.strip_prefix("I²C 网络 ").and_then(|s| s.strip_suffix(" 缺少上拉电阻")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("I²C 網路 {net} 缺少上拉電阻"),
            Lang::En => format!("I²C net {net} is missing a pull-up resistor"),
            Lang::Ja => format!("I²C ネット {net} にプルアップ抵抗がありません"),
            Lang::Ko => format!("I²C 네트 {net}에 풀업 저항이 없습니다"),
            Lang::De => format!("I²C-Netz {net} fehlt ein Pull-Up-Widerstand"),
            Lang::Fr => format!("Le réseau I²C {net} manque de résistance pull-up"),
            Lang::Es => format!("A la red I²C {net} le falta resistencia pull-up"),
        });
    }
    // 8) Smart Circuit Lint: "感性负载 {el} 缺少续流保护二极管"
    if let Some(el) = text.strip_prefix("感性负载 ").and_then(|s| s.strip_suffix(" 缺少续流保护二极管")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("感性負載 {el} 缺少續流保護二極體"),
            Lang::En => format!("Inductive load {el} is missing a flyback diode"),
            Lang::Ja => format!("誘導負荷 {el} にフライバックダイオードがありません"),
            Lang::Ko => format!("유도 부하 {el}에 플라이백 다이오드가 없습니다"),
            Lang::De => format!("Induktive Last {el} hat keine Freilaufdiode"),
            Lang::Fr => format!("La charge inductive {el} manque d'une diode de roue libre"),
            Lang::Es => format!("A la carga inductiva {el} le falta diodo volante"),
        });
    }
    // 9) Smart Circuit Lint: "过压风险：{el}.{pin} (3.3V) 误接到高压网 {net}"
    if let Some(rest) = text.strip_prefix("过压风险：") {
        if let Some((ep, net)) = rest.split_once(" (3.3V) 误接到高压网 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("過壓風險：{ep} (3.3V) 誤接到高壓網 {net}"),
                Lang::En => format!("Overvoltage risk: {ep} (3.3V) connected to high-voltage net {net}"),
                Lang::Ja => format!("過電圧警告: {ep} (3.3V) が高圧ネット {net} に接続されています"),
                Lang::Ko => format!("과전압 위험: {ep} (3.3V)가 고전압 네트 {net}에 연결됨"),
                Lang::De => format!("Überspannungsrisiko: {ep} (3,3V) an Hochspannungsnetz {net}"),
                Lang::Fr => format!("Risque de surtension : {ep} (3,3V) relié à {net}"),
                Lang::Es => format!("Riesgo de sobretensión: {ep} (3.3V) conectado a {net}"),
            });
        }
    }
    // 10) Smart Circuit Lint: "电源冲突：网 {name} 存在多个电源输出短接：{list}"
    if let Some(rest) = text.strip_prefix("电源冲突：网 ") {
        if let Some((net, list)) = rest.split_once(" 存在多个电源输出短接：") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("電源衝突：網路 {net} 存在多個電源輸出短接：{list}"),
                Lang::En => format!("Power short: net {net} has multiple power outputs shorted: {list}"),
                Lang::Ja => format!("電源短絡: ネット {net} に複数の電源出力が接続: {list}"),
                Lang::Ko => format!("전원 단락: 네트 {net}에 여러 전원 출력이 충돌: {list}"),
                Lang::De => format!("Stromkonflikt: Netz {net} hat mehrere kurzgeschlossene Ausgänge: {list}"),
                Lang::Fr => format!("Court-circuit d'alimentation sur {net} : {list}"),
                Lang::Es => format!("Cortocircuito de alimentación en {net}: {list}"),
            });
        }
    }
    None
}

/// 动态状态栏带参句式本地化（全部 8 语种保持自然语序并完整保留动态网名/位号/坐标/计数/路径）。
fn localize_dynamic(lang: Lang, text: &str) -> Option<String> {
    // 尾部附加提示："{msg}（有自动保存：文件→恢复自动保存）"
    if let Some(prefix) = text.strip_suffix("（有自动保存：文件→恢复自动保存）") {
        let base = localize(lang, prefix);
        let tail = match lang {
            Lang::Zh => "（有自动保存：文件→恢复自动保存）",
            Lang::ZhTw => "（有自動儲存：檔案→恢復自動儲存）",
            Lang::En => " (autosave available: File → Restore autosave)",
            Lang::Ja => "（自動保存あり: ファイル→自動保存を復元）",
            Lang::Ko => " (자동 저장 있음: 파일→자동 저장 복원)",
            Lang::De => " (Autosave vorhanden: Datei → Autosave wiederherstellen)",
            Lang::Fr => " (sauvegarde auto disponible : Fichier → Restaurer)",
            Lang::Es => " (autoguardado disponible: Archivo → Restaurar)",
        };
        return Some(format!("{base}{tail}"));
    }
    // 剪贴板复制/粘贴/格式错误
    if let Some(n) = text.strip_prefix("已复制 ").and_then(|s| s.strip_suffix(" 个元件到剪贴板")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已複製 {n} 個元件至剪貼簿"),
            Lang::En => format!("Copied {n} component(s) to clipboard"),
            Lang::Ja => format!("{n} 個の部品をクリップボードにコピーしました"),
            Lang::Ko => format!("{n}개 부품을 클립보드에 복사했습니다"),
            Lang::De => format!("{n} Bauteil(e) in die Zwischenablage kopiert"),
            Lang::Fr => format!("{n} composant(s) copié(s) dans le presse-papiers"),
            Lang::Es => format!("{n} componente(s) copiado(s) al portapapeles"),
        });
    }
    if let Some(n) = text.strip_prefix("已粘贴 ").and_then(|s| s.strip_suffix(" 个元件")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已貼上 {n} 個元件"),
            Lang::En => format!("Pasted {n} component(s)"),
            Lang::Ja => format!("{n} 個の部品を貼り付けました"),
            Lang::Ko => format!("{n}개 부품을 붙여넣었습니다"),
            Lang::De => format!("{n} Bauteil(e) eingefügt"),
            Lang::Fr => format!("{n} composant(s) collé(s)"),
            Lang::Es => format!("{n} componente(s) pegado(s)"),
        });
    }
    if let Some(err) = text.strip_prefix("剪贴板 JSON 解析失败：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("剪貼簿 JSON 解析失敗：{err}"),
            Lang::En => format!("Clipboard JSON parse error: {err}"),
            Lang::Ja => format!("クリップボード JSON 解析エラー: {err}"),
            Lang::Ko => format!("클립보드 JSON 구문 분석 실패: {err}"),
            Lang::De => format!("Zwischenablage-JSON-Fehler: {err}"),
            Lang::Fr => format!("Erreur JSON du presse-papiers : {err}"),
            Lang::Es => format!("Error al analizar JSON del portapapeles: {err}"),
        });
    }
    if let Some(fmt) = text.strip_prefix("不支持的剪贴板格式：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("不支援的剪貼簿格式：{fmt}"),
            Lang::En => format!("Unsupported clipboard format: {fmt}"),
            Lang::Ja => format!("未対応のクリップボード形式: {fmt}"),
            Lang::Ko => format!("지원되지 않는 클립보드 형식: {fmt}"),
            Lang::De => format!("Nicht unterstütztes Zwischenablageformat: {fmt}"),
            Lang::Fr => format!("Format de presse-papiers non pris en charge : {fmt}"),
            Lang::Es => format!("Formato de portapapeles no compatible: {fmt}"),
        });
    }
    // 选中连线 / 拖动连线 / 选中总线
    if let Some(net) = text.strip_prefix("选中连线 ").and_then(|s| s.strip_suffix("（拖动网名可沿导线滑动）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("選取連線 {net}（拖曳網名可沿導線滑動）"),
            Lang::En => format!("Selected net {net} (drag the net name to slide it along the wire)"),
            Lang::Ja => format!("ネット {net} を選択（ネット名をドラッグして配線に沿って移動）"),
            Lang::Ko => format!("네트 {net} 선택됨 (네트 이름을 드래그하여 배선 따라 이동)"),
            Lang::De => format!("Netz {net} ausgewählt (Netzname entlang der Leitung ziehen)"),
            Lang::Fr => format!("Réseau {net} sélectionné (glisser le nom le long du fil)"),
            Lang::Es => format!("Red {net} seleccionada (arrastrar nombre a lo largo del cable)"),
        });
    }
    if let Some(net) = text.strip_prefix("选中连线 ").and_then(|s| s.strip_suffix("（拖动改走线：拖段/拖拐点，Delete 断开）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("選取連線 {net}（拖曳改走線：拖段/拖拐點，Delete 中斷）"),
            Lang::En => format!("Selected net {net} (drag segment/corner to reroute; Delete disconnects)"),
            Lang::Ja => format!("ネット {net} を選択（線分/角をドラッグで配線変更、Delete で切断）"),
            Lang::Ko => format!("네트 {net} 선택됨 (구간/모서리 드래그로 재배선, Delete로 연결 해제)"),
            Lang::De => format!("Netz {net} ausgewählt (Segment/Ecke ziehen; Entf trennt)"),
            Lang::Fr => format!("Réseau {net} sélectionné (glisser segment/angle ; Suppr déconnecte)"),
            Lang::Es => format!("Red {net} seleccionada (arrastrar segmento/esquina; Supr desconecta)"),
        });
    }
    if let Some(net) = text.strip_prefix("选中连线 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("選取連線 {net}"),
            Lang::En => format!("Selected net {net}"),
            Lang::Ja => format!("ネット {net} を選択"),
            Lang::Ko => format!("네트 {net} 선택됨"),
            Lang::De => format!("Netz {net} ausgewählt"),
            Lang::Fr => format!("Réseau {net} sélectionné"),
            Lang::Es => format!("Red {net} seleccionada"),
        });
    }
    if let Some(net) = text.strip_prefix("拖动连线 ").and_then(|s| s.strip_suffix("（端点手柄可脱线/改接）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("拖曳連線 {net}（端點控制點可脫線/改接）"),
            Lang::En => format!("Drag wire {net} (endpoint handle: detach/reattach)"),
            Lang::Ja => format!("配線 {net} をドラッグ（端点ハンドルで着脱/再接続）"),
            Lang::Ko => format!("배선 {net} 드래그 (끝점 핸들로 분리/재연결)"),
            Lang::De => format!("Leitung {net} ziehen (Endpunkt-Griff: lösen/umstecken)"),
            Lang::Fr => format!("Glisser fil {net} (poignée d'extrémité : détacher/rattacher)"),
            Lang::Es => format!("Arrastrar cable {net} (manija de extremo: soltar/reconectar)"),
        });
    }
    if let Some(bus) = text.strip_prefix("选中总线 ").and_then(|s| s.strip_suffix("（Delete 删除）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("選取匯流排 {bus}（Delete 刪除）"),
            Lang::En => format!("Selected bus {bus} (Delete to remove)"),
            Lang::Ja => format!("バス {bus} を選択（Delete で削除）"),
            Lang::Ko => format!("버스 {bus} 선택됨 (Delete로 삭제)"),
            Lang::De => format!("Bus {bus} ausgewählt (Entf zum Löschen)"),
            Lang::Fr => format!("Bus {bus} sélectionné (Suppr pour supprimer)"),
            Lang::Es => format!("Bus {bus} seleccionado (Supr para eliminar)"),
        });
    }
    // 移动主干 / 移动连线 / 多端网
    if let Some(rest) = text.strip_prefix("移动主干 ") {
        if let Some((head, tail)) = rest.split_once("，推开 ") {
            if let Some(n) = tail.strip_suffix(" 条相邻走线") {
                return Some(match lang {
                    Lang::Zh => text.to_string(),
                    Lang::ZhTw => format!("移動主幹 {head}，推開 {n} 條相鄰走線"),
                    Lang::En => format!("Move trunk {head}, pushing {n} adjacent wire(s)"),
                    Lang::Ja => format!("幹線 {head} を移動（隣接 {n} 本の配線を押し出し）"),
                    Lang::Ko => format!("간선 {head} 이동 (인접 배선 {n}개 밀어냄)"),
                    Lang::De => format!("Hauptleitung {head} verschoben ({n} Nachbarleitungen verdrängt)"),
                    Lang::Fr => format!("Tronc {head} déplacé ({n} fil(s) adjacent(s) repoussé(s))"),
                    Lang::Es => format!("Troncal {head} movido (empujando {n} cable(s) adyacente(s))"),
                });
            }
        }
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("移動主幹 {rest}"),
            Lang::En => format!("Move trunk {rest}"),
            Lang::Ja => format!("幹線 {rest} を移動"),
            Lang::Ko => format!("간선 {rest} 이동"),
            Lang::De => format!("Hauptleitung {rest} verschoben"),
            Lang::Fr => format!("Tronc {rest} déplacé"),
            Lang::Es => format!("Troncal {rest} movido"),
        });
    }
    if let Some(rest) = text.strip_prefix("移动连线 ") {
        if let Some((head, tail)) = rest.split_once("，推开 ") {
            if let Some(n) = tail.strip_suffix(" 条相邻走线") {
                return Some(match lang {
                    Lang::Zh => text.to_string(),
                    Lang::ZhTw => format!("移動連線 {head}，推開 {n} 條相鄰走線"),
                    Lang::En => format!("Move wire {head}, pushing {n} adjacent wire(s)"),
                    Lang::Ja => format!("配線 {head} を移動（隣接 {n} 本の配線を押し出し）"),
                    Lang::Ko => format!("배선 {head} 이동 (인접 배선 {n}개 밀어냄)"),
                    Lang::De => format!("Leitung {head} verschoben ({n} Nachbarleitungen verdrängt)"),
                    Lang::Fr => format!("Fil {head} déplacé ({n} fil(s) adjacent(s) repoussé(s))"),
                    Lang::Es => format!("Cable {head} movido (empujando {n} cable(s) adyacente(s))"),
                });
            }
        }
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("移動連線 {rest}"),
            Lang::En => format!("Move wire {rest}"),
            Lang::Ja => format!("配線 {rest} を移動"),
            Lang::Ko => format!("배선 {rest} 이동"),
            Lang::De => format!("Leitung {rest} verschoben"),
            Lang::Fr => format!("Fil {rest} déplacé"),
            Lang::Es => format!("Cable {rest} movido"),
        });
    }
    if let Some(net) = text.strip_prefix("多端网 ").and_then(|s| s.strip_suffix("：拖动主干改变走线（分支随主干）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("多端網路 {net}：拖曳主幹改變走線（分支隨主幹）"),
            Lang::En => format!("Multi-pin net {net}: drag trunk to reroute (branches follow)"),
            Lang::Ja => format!("多ピンネット {net}: 幹線をドラッグして配線変更（分岐追従）"),
            Lang::Ko => format!("다중 핀 네트 {net}: 간선을 드래그하여 재배선 (분기 추종)"),
            Lang::De => format!("Mehrpin-Netz {net}: Hauptleitung ziehen zum Umleiten"),
            Lang::Fr => format!("Réseau multipoint {net} : glisser le tronc pour rerouter"),
            Lang::Es => format!("Red multipin {net}: arrastrar troncal para reenrutar"),
        });
    }
    // 拉线 / 连线提示
    if let Some(pin_ref) = text.strip_prefix("从 ").and_then(|s| s.strip_suffix(" 拉线：松在目标引脚上连接（Esc 取消）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("從 {pin_ref} 拉線：放開於目標腳位上連接（Esc 取消）"),
            Lang::En => format!("From {pin_ref} wire: release on a target pin to connect (Esc cancels)"),
            Lang::Ja => format!("{pin_ref} から配線: 接続先ピン上で離して接続（Esc で取消）"),
            Lang::Ko => format!("{pin_ref}에서 배선: 대상 핀 위에서 놓아 연결 (Esc 취소)"),
            Lang::De => format!("Von {pin_ref} verdrahten: auf Zielpin loslassen (Esc bricht ab)"),
            Lang::Fr => format!("Fil depuis {pin_ref} : relâcher sur une broche cible (Échap annule)"),
            Lang::Es => format!("Cable desde {pin_ref}: soltar en pin destino (Esc cancela)"),
        });
    }
    if let Some(pin_ref) = text.strip_prefix("连线起点 ").and_then(|s| s.strip_suffix("，再点目标引脚")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("連線起點 {pin_ref}，再點目標腳位"),
            Lang::En => format!("Wire start {pin_ref}, then click target pin"),
            Lang::Ja => format!("配線開始 {pin_ref}、次の接続先ピンをクリック"),
            Lang::Ko => format!("배선 시작 {pin_ref}, 대상 핀을 클릭하세요"),
            Lang::De => format!("Leitungsstart {pin_ref}, dann Zielpin klicken"),
            Lang::Fr => format!("Début du fil {pin_ref}, cliquez sur la broche cible"),
            Lang::Es => format!("Inicio de cable {pin_ref}, haga clic en el pin destino"),
        });
    }
    if let Some(pin_ref) = text.strip_prefix("已连到 ").and_then(|s| s.strip_suffix("；继续点下一引脚（Esc 结束）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已連到 {pin_ref}；繼續點下一腳位（Esc 結束）"),
            Lang::En => format!("Connected to {pin_ref}; click the next pin to continue (Esc to finish)"),
            Lang::Ja => format!("{pin_ref} に接続しました。次のピンをクリック（Esc で終了）"),
            Lang::Ko => format!("{pin_ref}에 연결됨; 다음 핀을 클릭하세요 (Esc 종료)"),
            Lang::De => format!("Verbunden mit {pin_ref}; nächsten Pin klicken (Esc beendet)"),
            Lang::Fr => format!("Connecté à {pin_ref} ; cliquez sur la broche suivante (Échap termine)"),
            Lang::Es => format!("Conectado a {pin_ref}; clic en siguiente pin (Esc finaliza)"),
        });
    }
    if let Some(pin_ref) = text.strip_prefix("引脚 ").and_then(|s| s.strip_suffix("：拖动拉出连线")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("腳位 {pin_ref}：拖曳拉出連線"),
            Lang::En => format!("Pin {pin_ref}: drag to draw a wire"),
            Lang::Ja => format!("ピン {pin_ref}: ドラッグして配線を引き出す"),
            Lang::Ko => format!("핀 {pin_ref}: 드래그하여 배선 연결"),
            Lang::De => format!("Pin {pin_ref}: ziehen zum Verdrahten"),
            Lang::Fr => format!("Broche {pin_ref} : glisser pour tirer un fil"),
            Lang::Es => format!("Pin {pin_ref}: arrastrar para trazar cable"),
        });
    }
    // 拓扑连线操作
    if let Some(net) = text.strip_prefix("已连线 → 网 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已連線 → 網路 {net}"),
            Lang::En => format!("Connected → net {net}"),
            Lang::Ja => format!("接続済み → ネット {net}"),
            Lang::Ko => format!("연결됨 → 네트 {net}"),
            Lang::De => format!("Verbunden → Netz {net}"),
            Lang::Fr => format!("Connecté → réseau {net}"),
            Lang::Es => format!("Conectado → red {net}"),
        });
    }
    if let Some(rest) = text.strip_prefix("已脱线：").and_then(|s| s.strip_suffix(" 断开")) {
        if let Some((r, net)) = rest.split_once(" 从网 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("已脫線：{r} 從網路 {net} 中斷"),
                Lang::En => format!("Detached: {r} from net {net} disconnected"),
                Lang::Ja => format!("切断: {r} をネット {net} から切り離しました"),
                Lang::Ko => format!("분리됨: {r}이(가) 네트 {net}에서 해제됨"),
                Lang::De => format!("Gelöst: {r} von Netz {net} getrennt"),
                Lang::Fr => format!("Détaché : {r} déconnecté du réseau {net}"),
                Lang::Es => format!("Desconectado: {r} de la red {net}"),
            });
        }
    }
    if let Some(rest) = text.strip_prefix("已改接 ") {
        if let Some((old, new)) = rest.split_once(" → ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("已改接 {old} → {new}"),
                Lang::En => format!("Reconnected {old} → {new}"),
                Lang::Ja => format!("接続変更 {old} → {new}"),
                Lang::Ko => format!("재연결 {old} → {new}"),
                Lang::De => format!("Umverbunden {old} → {new}"),
                Lang::Fr => format!("Reconnecté {old} → {new}"),
                Lang::Es => format!("Reconectado {old} → {new}"),
            });
        }
    }
    if let Some(n) = text.strip_prefix("已断开 ").and_then(|s| s.strip_suffix(" 条连线")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已中斷 {n} 條連線"),
            Lang::En => format!("Disconnected {n} nets"),
            Lang::Ja => format!("{n} 本のネットを切断しました"),
            Lang::Ko => format!("{n}개 네트 연결 해제됨"),
            Lang::De => format!("{n} Netze getrennt"),
            Lang::Fr => format!("{n} réseau(x) déconnecté(s)"),
            Lang::Es => format!("{n} red(es) desconectada(s)"),
        });
    }
    if let Some(rest) = text.strip_prefix("A* 自动布线完成：").and_then(|s| s.strip_suffix(" 条失败")) {
        if let Some((r, f)) = rest.split_once(" 条，") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("A* 自動佈線完成：{r} 條，{f} 條失敗"),
                Lang::En => format!("A* auto-route done: {r} routed, {f} failed"),
                Lang::Ja => format!("A* 自動配線完了: {r} 本成功、{f} 本失敗"),
                Lang::Ko => format!("A* 자동 배선 완료: {r}개 성공, {f}개 실패"),
                Lang::De => format!("A* Auto-Routing fertig: {r} geroutet, {f} fehlgeschlagen"),
                Lang::Fr => format!("Routage auto A* terminé : {r} routé(s), {f} échoué(s)"),
                Lang::Es => format!("Autorruteo A* completado: {r} enrutadas, {f} fallidas"),
            });
        }
    }
    if let Some(name) = text.strip_prefix("网名 ").and_then(|s| s.strip_suffix(" 已存在")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("網名 {name} 已存在"),
            Lang::En => format!("Net name {name} already exists"),
            Lang::Ja => format!("ネット名 {name} は既に存在します"),
            Lang::Ko => format!("네트 이름 {name}이(가) 이미 존재합니다"),
            Lang::De => format!("Netzname {name} existiert bereits"),
            Lang::Fr => format!("Le nom de réseau {name} existe déjà"),
            Lang::Es => format!("El nombre de red {name} ya existe"),
        });
    }
    if let Some(net) = text.strip_prefix("已重命名网络为 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已重新命名網路為 {net}"),
            Lang::En => format!("Renamed net to {net}"),
            Lang::Ja => format!("ネット名を {net} に変更しました"),
            Lang::Ko => format!("네트 이름을 {net}(으)로 변경함"),
            Lang::De => format!("Netz umbenannt in {net}"),
            Lang::Fr => format!("Réseau renommé en {net}"),
            Lang::Es => format!("Red renombrada a {net}"),
        });
    }
    if let Some(rest) = text.strip_prefix("已重命名 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已重新命名 {rest}"),
            Lang::En => format!("Renamed {rest}"),
            Lang::Ja => format!("名前変更 {rest}"),
            Lang::Ko => format!("이름 변경 {rest}"),
            Lang::De => format!("Umbenannt {rest}"),
            Lang::Fr => format!("Renommé {rest}"),
            Lang::Es => format!("Renombrado {rest}"),
        });
    }
    if let Some(net) = text.strip_prefix("重命名连线 · 当前 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("重新命名連線 · 目前 {net}"),
            Lang::En => format!("Rename net · current {net}"),
            Lang::Ja => format!("ネット名変更 · 現在 {net}"),
            Lang::Ko => format!("네트 이름 바꾸기 · 현재 {net}"),
            Lang::De => format!("Netz umbenennen · aktuell {net}"),
            Lang::Fr => format!("Renommer réseau · actuel {net}"),
            Lang::Es => format!("Renombrar red · actual {net}"),
        });
    }
    if let Some(id) = text.strip_prefix("重命名 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("重新命名 {id}"),
            Lang::En => format!("Rename {id}"),
            Lang::Ja => format!("{id} の名前変更"),
            Lang::Ko => format!("{id} 이름 바꾸기"),
            Lang::De => format!("{id} umbenennen"),
            Lang::Fr => format!("Renommer {id}"),
            Lang::Es => format!("Renombrar {id}"),
        });
    }
    // 标签 / 总线 / 文本 / 元件放置 / 子图
    if let Some(net) = text.strip_prefix("已放置全局网络标签 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置全域網路標籤 {net}"),
            Lang::En => format!("Placed global net label {net}"),
            Lang::Ja => format!("グローバルネットラベル {net} を配置しました"),
            Lang::Ko => format!("전역 네트 라벨 {net} 배치됨"),
            Lang::De => format!("Globales Netzlabel {net} platziert"),
            Lang::Fr => format!("Étiquette réseau globale {net} placée"),
            Lang::Es => format!("Etiqueta de red global {net} colocada"),
        });
    }
    if let Some(net) = text.strip_prefix("已放置本地网络标签 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置本地網路標籤 {net}"),
            Lang::En => format!("Placed local net label {net}"),
            Lang::Ja => format!("ローカルネットラベル {net} を配置しました"),
            Lang::Ko => format!("로컬 네트 라벨 {net} 배치됨"),
            Lang::De => format!("Lokales Netzlabel {net} platziert"),
            Lang::Fr => format!("Étiquette réseau locale {net} placée"),
            Lang::Es => format!("Etiqueta de red local {net} colocada"),
        });
    }
    if let Some(name) = text.strip_prefix("已放置总线 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置匯流排 {name}"),
            Lang::En => format!("Placed bus {name}"),
            Lang::Ja => format!("バス {name} を配置しました"),
            Lang::Ko => format!("버스 {name} 배치됨"),
            Lang::De => format!("Bus {name} platziert"),
            Lang::Fr => format!("Bus {name} placé"),
            Lang::Es => format!("Bus {name} colocado"),
        });
    }
    if let Some(name) = text.strip_prefix("已删除总线 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已刪除匯流排 {name}"),
            Lang::En => format!("Deleted bus {name}"),
            Lang::Ja => format!("バス {name} を削除しました"),
            Lang::Ko => format!("버스 {name} 삭제됨"),
            Lang::De => format!("Bus {name} gelöscht"),
            Lang::Fr => format!("Bus {name} supprimé"),
            Lang::Es => format!("Bus {name} eliminado"),
        });
    }
    if let Some(id) = text.strip_prefix("已放置文本 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置文字 {id}"),
            Lang::En => format!("Placed text {id}"),
            Lang::Ja => format!("テキスト {id} を配置しました"),
            Lang::Ko => format!("텍스트 {id} 배치됨"),
            Lang::De => format!("Text {id} platziert"),
            Lang::Fr => format!("Texte {id} placé"),
            Lang::Es => format!("Texto {id} colocado"),
        });
    }
    if let Some(rail) = text.strip_prefix("已放置电源/地 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置電源/地 {rail}"),
            Lang::En => format!("Placed power/GND {rail}"),
            Lang::Ja => format!("電源/GND {rail} を配置しました"),
            Lang::Ko => format!("전원/접지 {rail} 배치됨"),
            Lang::De => format!("Strom/Masse {rail} platziert"),
            Lang::Fr => format!("Alimentation/Masse {rail} placée"),
            Lang::Es => format!("Alimentación/Tierra {rail} colocada"),
        });
    }
    if let Some(rest) = text.strip_prefix("已重新加载器件库") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已重新載入元件庫{rest}"),
            Lang::En => format!("Component library reloaded{rest}"),
            Lang::Ja => format!("部品ライブラリを再読込しました{rest}"),
            Lang::Ko => format!("부품 라이브러리를 새로고침했습니다{rest}"),
            Lang::De => format!("Bauteilbibliothek neu geladen{rest}"),
            Lang::Fr => format!("Bibliothèque rechargée{rest}"),
            Lang::Es => format!("Biblioteca recargada{rest}"),
        });
    }
    if let Some(name) = text.strip_prefix("已导入元器件包 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已匯入元件包 {name}"),
            Lang::En => format!("Imported component package {name}"),
            Lang::Ja => format!("部品パッケージ {name} をインポートしました"),
            Lang::Ko => format!("부품 패키지 {name}을(를) 가져왔습니다"),
            Lang::De => format!("Bauteilpaket {name} importiert"),
            Lang::Fr => format!("Paquet de composants {name} importé"),
            Lang::Es => format!("Paquete de componentes {name} importado"),
        });
    }
    if let Some(err) = text.strip_prefix("导入元器件包失败：").or_else(|| text.strip_prefix("导入元器件包失败: ")) {
        let sub = localize(lang, err);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("匯入元件包失敗：{sub}"),
            Lang::En => format!("Failed to import component package: {sub}"),
            Lang::Ja => format!("部品パッケージのインポート失敗: {sub}"),
            Lang::Ko => format!("부품 패키지 가져오기 실패: {sub}"),
            Lang::De => format!("Import des Bauteilpakets fehlgeschlagen: {sub}"),
            Lang::Fr => format!("Échec de l'import du paquet : {sub}"),
            Lang::Es => format!("Error al importar paquete: {sub}"),
        });
    }
    if let Some(label) = text.strip_prefix("已导入 KiCad ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已匯入 KiCad {label}"),
            Lang::En => format!("Imported KiCad {label}"),
            Lang::Ja => format!("KiCad {label} をインポートしました"),
            Lang::Ko => format!("KiCad {label}을(를) 가져왔습니다"),
            Lang::De => format!("KiCad {label} importiert"),
            Lang::Fr => format!("KiCad {label} importé"),
            Lang::Es => format!("KiCad {label} importado"),
        });
    }
    if let Some(err) = text.strip_prefix("导入 KiCad 失败：").or_else(|| text.strip_prefix("导入 KiCad 失败: ")) {
        let sub = localize(lang, err);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("匯入 KiCad 失敗：{sub}"),
            Lang::En => format!("Failed to import KiCad: {sub}"),
            Lang::Ja => format!("KiCad インポート失敗: {sub}"),
            Lang::Ko => format!("KiCad 가져오기 실패: {sub}"),
            Lang::De => format!("KiCad-Import fehlgeschlagen: {sub}"),
            Lang::Fr => format!("Échec d'import KiCad : {sub}"),
            Lang::Es => format!("Error al importar KiCad: {sub}"),
        });
    }
    if let Some(label) = text.strip_prefix("已导入立创EDA ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已匯入立創EDA {label}"),
            Lang::En => format!("Imported EasyEDA {label}"),
            Lang::Ja => format!("EasyEDA {label} をインポートしました"),
            Lang::Ko => format!("EasyEDA {label}을(를) 가져왔습니다"),
            Lang::De => format!("EasyEDA {label} importiert"),
            Lang::Fr => format!("EasyEDA {label} importé"),
            Lang::Es => format!("EasyEDA {label} importado"),
        });
    }
    if let Some(err) = text.strip_prefix("导入立创EDA 失败：").or_else(|| text.strip_prefix("导入立创EDA 失败: ")) {
        let sub = localize(lang, err);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("匯入立創EDA 失敗：{sub}"),
            Lang::En => format!("Failed to import EasyEDA: {sub}"),
            Lang::Ja => format!("EasyEDA インポート失敗: {sub}"),
            Lang::Ko => format!("EasyEDA 가져오기 실패: {sub}"),
            Lang::De => format!("EasyEDA-Import fehlgeschlagen: {sub}"),
            Lang::Fr => format!("Échec d'import EasyEDA : {sub}"),
            Lang::Es => format!("Error al importar EasyEDA: {sub}"),
        });
    }
    if let Some(err) = text.strip_prefix("粘贴失败：").or_else(|| text.strip_prefix("粘贴失败: ")) {
        let sub = localize(lang, err);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("貼上失敗：{sub}"),
            Lang::En => format!("Paste failed: {sub}"),
            Lang::Ja => format!("貼り付け失敗: {sub}"),
            Lang::Ko => format!("붙여넣기 실패: {sub}"),
            Lang::De => format!("Einfügen fehlgeschlagen: {sub}"),
            Lang::Fr => format!("Échec du collage : {sub}"),
            Lang::Es => format!("Error al pegar: {sub}"),
        });
    }
    if let Some(disp) = text.strip_prefix("已放置 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已放置 {disp}"),
            Lang::En => format!("Placed {disp}"),
            Lang::Ja => format!("{disp} を配置しました"),
            Lang::Ko => format!("{disp} 배치됨"),
            Lang::De => format!("{disp} platziert"),
            Lang::Fr => format!("{disp} placé"),
            Lang::Es => format!("{disp} colocado"),
        });
    }
    if let Some(net) = text.strip_prefix("已切换为实体走线：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已切換為實體走線：{net}"),
            Lang::En => format!("Switched to physical wire: {net}"),
            Lang::Ja => format!("物理配線に切替: {net}"),
            Lang::Ko => format!("물리적 배선으로 전환: {net}"),
            Lang::De => format!("Auf physische Leitung umgeschaltet: {net}"),
            Lang::Fr => format!("Passé en fil physique : {net}"),
            Lang::Es => format!("Cambiado a cable físico: {net}"),
        });
    }
    if let Some(net) = text.strip_prefix("已切换为远程标签接线：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已切換為遠端標籤接線：{net}"),
            Lang::En => format!("Switched to remote label: {net}"),
            Lang::Ja => format!("リモートラベル配線に切替: {net}"),
            Lang::Ko => format!("원격 라벨 배선으로 전환: {net}"),
            Lang::De => format!("Auf Remote-Label umgeschaltet: {net}"),
            Lang::Fr => format!("Passé en étiquette distante : {net}"),
            Lang::Es => format!("Cambiado a etiqueta remota: {net}"),
        });
    }
    if let Some(net) = text.strip_prefix("已移动远程标签 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已移動遠端標籤 {net}"),
            Lang::En => format!("Moved remote label {net}"),
            Lang::Ja => format!("リモートラベル {net} を移動しました"),
            Lang::Ko => format!("원격 라벨 {net} 이동됨"),
            Lang::De => format!("Remote-Label {net} verschoben"),
            Lang::Fr => format!("Étiquette distante {net} déplacée"),
            Lang::Es => format!("Etiqueta remota {net} movida"),
        });
    }
    if let Some(sh) = text.strip_prefix("进入子图 ").and_then(|s| s.strip_suffix("（文件→返回上级图纸）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("進入子圖 {sh}（檔案→返回上級圖紙）"),
            Lang::En => format!("Entered sheet {sh} (File → Go to parent sheet)"),
            Lang::Ja => format!("サブシート {sh} に入りました（ファイル→親シートに戻る）"),
            Lang::Ko => format!("서브시트 {sh} 진입 (파일→상위 시트로 이동)"),
            Lang::De => format!("Unterblatt {sh} geöffnet (Datei → Zum übergeordneten Blatt)"),
            Lang::Fr => format!("Sous-feuille {sh} ouverte (Fichier → Feuille parente)"),
            Lang::Es => format!("Entrado en subhoja {sh} (Archivo → Hoja superior)"),
        });
    }
    if let Some(e) = text.strip_prefix("打开子图失败：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("開啟子圖失敗：{e}"),
            Lang::En => format!("Failed to open sheet: {e}"),
            Lang::Ja => format!("サブシートを開けません: {e}"),
            Lang::Ko => format!("서브시트 열기 실패: {e}"),
            Lang::De => format!("Unterblatt konnte nicht geöffnet werden: {e}"),
            Lang::Fr => format!("Échec d'ouverture de sous-feuille : {e}"),
            Lang::Es => format!("Error al abrir subhoja: {e}"),
        });
    }
    if let Some(depth) = text.strip_prefix("返回上级图纸（层级 ").and_then(|s| s.strip_suffix(" 层）")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("返回上級圖紙（層級 {depth} 層）"),
            Lang::En => format!("Back to parent sheet (depth {depth})"),
            Lang::Ja => format!("親シートに戻りました（階層 {depth}）"),
            Lang::Ko => format!("상위 시트로 복귀 (깊이 {depth})"),
            Lang::De => format!("Zurück zum übergeordneten Blatt (Tiefe {depth})"),
            Lang::Fr => format!("Retour à la feuille parente (niveau {depth})"),
            Lang::Es => format!("De vuelta a hoja superior (nivel {depth})"),
        });
    }
    if let Some(g) = text.strip_prefix("网格 = ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("網格 = {g}"),
            Lang::En => format!("Grid = {g}"),
            Lang::Ja => format!("グリッド = {g}"),
            Lang::Ko => format!("그리드 = {g}"),
            Lang::De => format!("Raster = {g}"),
            Lang::Fr => format!("Grille = {g}"),
            Lang::Es => format!("Cuadrícula = {g}"),
        });
    }
    if let Some(sz) = text.strip_prefix("图纸 = ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("圖紙 = {sz}"),
            Lang::En => format!("Sheet = {sz}"),
            Lang::Ja => format!("シート = {sz}"),
            Lang::Ko => format!("시트 = {sz}"),
            Lang::De => format!("Blatt = {sz}"),
            Lang::Fr => format!("Feuille = {sz}"),
            Lang::Es => format!("Hoja = {sz}"),
        });
    }
    // 探针 / ERC / 定位 / 拖拽放置 / 时间轴
    if let Some(net) = text.strip_prefix("已添加探针 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已新增探針 {net}"),
            Lang::En => format!("Added probe {net}"),
            Lang::Ja => format!("プローブ {net} を追加しました"),
            Lang::Ko => format!("프로브 {net} 추가됨"),
            Lang::De => format!("Sonde {net} hinzugefügt"),
            Lang::Fr => format!("Sonde {net} ajoutée"),
            Lang::Es => format!("Sonda {net} añadida"),
        });
    }
    if let Some(net) = text.strip_prefix("已移除探针 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已移除探針 {net}"),
            Lang::En => format!("Removed probe {net}"),
            Lang::Ja => format!("プローブ {net} を削除しました"),
            Lang::Ko => format!("프로브 {net} 제거됨"),
            Lang::De => format!("Sonde {net} entfernt"),
            Lang::Fr => format!("Sonde {net} retirée"),
            Lang::Es => format!("Sonda {net} quitada"),
        });
    }
    if let Some(at) = text.strip_prefix("跳转到 ERC：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("跳轉到 ERC：{at}"),
            Lang::En => format!("Jump to ERC: {at}"),
            Lang::Ja => format!("ERC 箇所へ移動: {at}"),
            Lang::Ko => format!("ERC 위치로 이동: {at}"),
            Lang::De => format!("Zu ERC springen: {at}"),
            Lang::Fr => format!("Aller à ERC : {at}"),
            Lang::Es => format!("Ir a ERC: {at}"),
        });
    }
    if let Some(r) = text.strip_prefix("定位引脚 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("定位腳位 {r}"),
            Lang::En => format!("Zoom to pin {r}"),
            Lang::Ja => format!("ピン {r} にフォーカス"),
            Lang::Ko => format!("핀 {r} 위치로 이동"),
            Lang::De => format!("Auf Pin {r} zoomen"),
            Lang::Fr => format!("Zoomer sur la broche {r}"),
            Lang::Es => format!("Enfocar pin {r}"),
        });
    }
    if let Some(name) = text.strip_prefix("拖到画布放置 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("拖到畫布放置 {name}"),
            Lang::En => format!("Drag to canvas to place {name}"),
            Lang::Ja => format!("キャンバスへドラッグして {name} を配置"),
            Lang::Ko => format!("캔버스로 드래그하여 {name} 배치"),
            Lang::De => format!("Auf Fläche ziehen, um {name} zu platzieren"),
            Lang::Fr => format!("Glisser sur le canevas pour placer {name}"),
            Lang::Es => format!("Arrastrar al lienzo para colocar {name}"),
        });
    }
    if let Some(k) = text.strip_prefix("时间轴跳到样本 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("時間軸跳到樣本 {k}"),
            Lang::En => format!("Timeline jumped to sample {k}"),
            Lang::Ja => format!("タイムラインがサンプル {k} へ移動しました"),
            Lang::Ko => format!("타임라인이 샘플 {k}(으)로 이동함"),
            Lang::De => format!("Zeitleiste zu Sample {k} gesprungen"),
            Lang::Fr => format!("Chronologie déplacée à l'échantillon {k}"),
            Lang::Es => format!("Línea de tiempo saltó a muestra {k}"),
        });
    }
    // 导出 / 读写错误
    for (prefix, tw, en, ja, ko, de, fr, es) in [
        ("已导出网表 ", "已匯出網表 ", "Exported netlist ", "ネットリストを出力: ", "넷리스트 내보내기 완료: ", "Netzliste exportiert: ", "Netlist exportée : ", "Netlist exportada: "),
        ("已导出 SVG ", "已匯出 SVG ", "Exported SVG ", "SVG を出力: ", "SVG 내보내기 완료: ", "SVG exportiert: ", "SVG exporté : ", "SVG exportado: "),
        ("已导出 PDF ", "已匯出 PDF ", "Exported PDF ", "PDF を出力: ", "PDF 내보내기 완료: ", "PDF exportiert: ", "PDF exporté : ", "PDF exportado: "),
        ("已导出 KiCad ", "已匯出 KiCad ", "Exported KiCad ", "KiCad を出力: ", "KiCad 내보내기 완료: ", "KiCad exportiert: ", "KiCad exporté : ", "KiCad exportado: "),
        ("已导出 EasyEDA ", "已匯出 EasyEDA ", "Exported EasyEDA ", "EasyEDA を出力: ", "EasyEDA 내보내기 완료: ", "EasyEDA exportiert: ", "EasyEDA exporté : ", "EasyEDA exportado: "),
        ("已导出 SPICE ", "已匯出 SPICE ", "Exported SPICE ", "SPICE を出力: ", "SPICE 내보내기 완료: ", "SPICE exportiert: ", "SPICE exporté : ", "SPICE exportado: "),
        ("已导出 BOM ", "已匯出 BOM ", "Exported BOM ", "BOM を出力: ", "BOM 내보내기 완료: ", "BOM exportiert: ", "BOM exportée : ", "BOM exportada: "),
        ("已导出波形 ", "已匯出波形 ", "Exported waveform ", "波形を出力: ", "파형 내보내기 완료: ", "Wellenform exportiert: ", "Onde exportée : ", "Onda exportada: "),
        ("已导出 ", "已匯出 ", "Exported ", "出力: ", "내보내기 완료: ", "Exportiert: ", "Exporté : ", "Exportado: "),
    ] {
        if let Some(p) = text.strip_prefix(prefix) {
            let head = match lang {
                Lang::Zh => prefix,
                Lang::ZhTw => tw,
                Lang::En => en,
                Lang::Ja => ja,
                Lang::Ko => ko,
                Lang::De => de,
                Lang::Fr => fr,
                Lang::Es => es,
            };
            return Some(format!("{head}{p}"));
        }
    }
    if let Some(err) = text.strip_prefix("写波形失败：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("寫入波形失敗：{err}"),
            Lang::En => format!("Failed to write waveform: {err}"),
            Lang::Ja => format!("波形の書き込み失敗: {err}"),
            Lang::Ko => format!("파형 쓰기 실패: {err}"),
            Lang::De => format!("Wellenform konnte nicht geschrieben werden: {err}"),
            Lang::Fr => format!("Échec d'écriture de l'onde : {err}"),
            Lang::Es => format!("Error al escribir onda: {err}"),
        });
    }
    if let Some(rest) = text.strip_prefix("写 ") {
        if let Some((path, err)) = rest.split_once(" 失败：") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("寫入 {path} 失敗：{err}"),
                Lang::En => format!("Failed to write {path}: {err}"),
                Lang::Ja => format!("{path} の書き込み失敗: {err}"),
                Lang::Ko => format!("{path} 쓰기 실패: {err}"),
                Lang::De => format!("Schreiben fehlgeschlagen ({path}): {err}"),
                Lang::Fr => format!("Échec d'écriture de {path} : {err}"),
                Lang::Es => format!("Error al escribir {path}: {err}"),
            });
        }
    }
    if let Some(err) = text.strip_prefix("读取失败：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("讀取失敗：{err}"),
            Lang::En => format!("Read failed: {err}"),
            Lang::Ja => format!("読み込み失敗: {err}"),
            Lang::Ko => format!("읽기 실패: {err}"),
            Lang::De => format!("Lesen fehlgeschlagen: {err}"),
            Lang::Fr => format!("Échec de lecture : {err}"),
            Lang::Es => format!("Error de lectura: {err}"),
        });
    }
    if let Some(p) = text.strip_prefix("找不到 ECharts 资源：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("找不到 ECharts 資源：{p}"),
            Lang::En => format!("ECharts asset not found: {p}"),
            Lang::Ja => format!("ECharts アセットが見つかりません: {p}"),
            Lang::Ko => format!("ECharts 리소스를 찾을 수 없음: {p}"),
            Lang::De => format!("ECharts-Ressource nicht gefunden: {p}"),
            Lang::Fr => format!("Ressource ECharts introuvable : {p}"),
            Lang::Es => format!("Recurso ECharts no encontrado: {p}"),
        });
    }
    // 项目 / 固件 / 仿真 / 启动 / 参数 / 外设状态
    if let Some(disp) = text.strip_prefix("已打开项目 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已開啟專案 {disp}"),
            Lang::En => format!("Opened project {disp}"),
            Lang::Ja => format!("プロジェクト {disp} を開きました"),
            Lang::Ko => format!("프로젝트 {disp} 열림"),
            Lang::De => format!("Projekt {disp} geöffnet"),
            Lang::Fr => format!("Projet {disp} ouvert"),
            Lang::Es => format!("Proyecto {disp} abierto"),
        });
    }
    if let Some(name) = text.strip_prefix("已加载固件 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已載入韌體 {name}"),
            Lang::En => format!("Loaded firmware {name}"),
            Lang::Ja => format!("ファームウェア {name} を読み込みました"),
            Lang::Ko => format!("펌웨어 {name} 로드됨"),
            Lang::De => format!("Firmware {name} geladen"),
            Lang::Fr => format!("Firmware {name} chargé"),
            Lang::Es => format!("Firmware {name} cargado"),
        });
    }
    if let Some(name) = text.strip_prefix("已加载示例 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已載入範例 {name}"),
            Lang::En => format!("Loaded example {name}"),
            Lang::Ja => format!("サンプル {name} を読み込みました"),
            Lang::Ko => format!("예제 {name} 로드됨"),
            Lang::De => format!("Beispiel {name} geladen"),
            Lang::Fr => format!("Exemple {name} chargé"),
            Lang::Es => format!("Ejemplo {name} cargado"),
        });
    }
    if let Some(n) = text.strip_prefix("已加载 ").and_then(|s| s.strip_suffix(" 张 IC/NFC 卡片测试数据")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已載入 {n} 張 IC/NFC 卡片測試資料"),
            Lang::En => format!("Loaded {n} IC/NFC test cards"),
            Lang::Ja => format!("{n} 枚の IC/NFC テストカードを読み込みました"),
            Lang::Ko => format!("IC/NFC 테스트 카드 {n}장 로드됨"),
            Lang::De => format!("{n} IC/NFC-Testkarten geladen"),
            Lang::Fr => format!("{n} carte(s) test IC/NFC chargée(s)"),
            Lang::Es => format!("{n} tarjeta(s) de prueba IC/NFC cargada(s)"),
        });
    }
    if let Some(err) = text.strip_prefix("加载卡片数据失败：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("載入卡片資料失敗：{err}"),
            Lang::En => format!("Failed to load card data: {err}"),
            Lang::Ja => format!("カードデータ読込失敗: {err}"),
            Lang::Ko => format!("카드 데이터 로드 실패: {err}"),
            Lang::De => format!("Kartendaten konnten nicht geladen werden: {err}"),
            Lang::Fr => format!("Échec de chargement des cartes : {err}"),
            Lang::Es => format!("Error al cargar datos de tarjeta: {err}"),
        });
    }
    if let Some(name) = text.strip_prefix("已切换芯片型号：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("已切換晶片型號：{name}"),
            Lang::En => format!("Switched MCU model: {name}"),
            Lang::Ja => format!("MCU モデルを切替: {name}"),
            Lang::Ko => format!("MCU 모델 전환됨: {name}"),
            Lang::De => format!("MCU-Modell gewechselt: {name}"),
            Lang::Fr => format!("Modèle MCU changé : {name}"),
            Lang::Es => format!("Modelo MCU cambiado: {name}"),
        });
    }
    if let Some(p) = text.strip_prefix("找不到固件文件：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("找不到韌體檔案：{p}"),
            Lang::En => format!("Firmware file not found: {p}"),
            Lang::Ja => format!("ファームウェアが見つかりません: {p}"),
            Lang::Ko => format!("펌웨어 파일을 찾을 수 없음: {p}"),
            Lang::De => format!("Firmware-Datei nicht gefunden: {p}"),
            Lang::Fr => format!("Fichier firmware introuvable : {p}"),
            Lang::Es => format!("Archivo de firmware no encontrado: {p}"),
        });
    }
    if let Some(rest) = text.strip_prefix("正在仿真 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("正在模擬 {rest}"),
            Lang::En => format!("Simulating {rest}"),
            Lang::Ja => format!("シミュレーション中 {rest}"),
            Lang::Ko => format!("시뮬레이션 중 {rest}"),
            Lang::De => format!("Simuliere {rest}"),
            Lang::Fr => format!("Simulation de {rest}"),
            Lang::Es => format!("Simulando {rest}"),
        });
    }
    if let Some(msg) = text.strip_prefix("固件仿真完成：") {
        let sub = localize(lang, msg);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("韌體模擬完成：{sub}"),
            Lang::En => format!("Firmware simulation done: {sub}"),
            Lang::Ja => format!("ファームウェア模擬完了: {sub}"),
            Lang::Ko => format!("펌웨어 시뮬레이션 완료: {sub}"),
            Lang::De => format!("Firmware-Simulation fertig: {sub}"),
            Lang::Fr => format!("Simulation firmware terminée : {sub}"),
            Lang::Es => format!("Simulación de firmware completada: {sub}"),
        });
    }
    if let Some(msg) = text.strip_prefix("运行固件失败：") {
        let sub = localize(lang, msg);
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("執行韌體失敗：{sub}"),
            Lang::En => format!("Firmware run failed: {sub}"),
            Lang::Ja => format!("ファームウェア実行失敗: {sub}"),
            Lang::Ko => format!("펌웨어 실행 실패: {sub}"),
            Lang::De => format!("Firmware-Ausführung fehlgeschlagen: {sub}"),
            Lang::Fr => format!("Échec d'exécution du firmware : {sub}"),
            Lang::Es => format!("Error al ejecutar firmware: {sub}"),
        });
    }
    if let Some(rest) = text.strip_prefix("无法启动 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("無法啟動 {rest}"),
            Lang::En => format!("Failed to launch {rest}"),
            Lang::Ja => format!("起動失敗: {rest}"),
            Lang::Ko => format!("실행 실패: {rest}"),
            Lang::De => format!("Start fehlgeschlagen: {rest}"),
            Lang::Fr => format!("Échec de lancement : {rest}"),
            Lang::Es => format!("Error al iniciar: {rest}"),
        });
    }
    if let Some(n) = text.strip_prefix("组件包 ").and_then(|s| s.strip_suffix(" 个 · 场景已加载")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("元件包 {n} 個 · 場景已載入"),
            Lang::En => format!("Packages {n} · scene loaded"),
            Lang::Ja => format!("パッケージ {n} 件 · シート読込済み"),
            Lang::Ko => format!("패키지 {n}개 · 시트 로드됨"),
            Lang::De => format!("Pakete {n} · Blatt geladen"),
            Lang::Fr => format!("Paquets {n} · feuille chargée"),
            Lang::Es => format!("Paquetes {n} · hoja cargada"),
        });
    }
    if let Some(n) = text.strip_prefix("组件包 ").and_then(|s| s.strip_suffix(" · 场景已加载")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("元件包 {n} · 場景已載入"),
            Lang::En => format!("Packages {n} · scene loaded"),
            Lang::Ja => format!("パッケージ {n} · シート読込済み"),
            Lang::Ko => format!("패키지 {n} · 시트 로드됨"),
            Lang::De => format!("Pakete {n} · Blatt geladen"),
            Lang::Fr => format!("Paquets {n} · feuille chargée"),
            Lang::Es => format!("Paquetes {n} · hoja cargada"),
        });
    }
    if let Some(v) = text.strip_prefix("无效数值：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("無效數值：{v}"),
            Lang::En => format!("Invalid value: {v}"),
            Lang::Ja => format!("無効な値: {v}"),
            Lang::Ko => format!("잘못된 값: {v}"),
            Lang::De => format!("Ungültiger Wert: {v}"),
            Lang::Fr => format!("Valeur invalide : {v}"),
            Lang::Es => format!("Valor no válido: {v}"),
        });
    }
    if let Some((left, right)) = text.split_once(" 参数 ") {
        if let Some(key) = right.strip_suffix(" 已恢复默认") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("{left} 參數 {key} 已恢復預設"),
                Lang::En => format!("{left} param {key} reset to default"),
                Lang::Ja => format!("{left} パラメータ {key} を初期値に戻しました"),
                Lang::Ko => format!("{left} 파라미터 {key} 기본값 복원됨"),
                Lang::De => format!("{left} Parameter {key} auf Standard zurückgesetzt"),
                Lang::Fr => format!("{left} paramètre {key} réinitialisé"),
                Lang::Es => format!("{left} parámetro {key} restablecido"),
            });
        }
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("{left} 參數 {right}"),
            Lang::En => format!("{left} param {right}"),
            Lang::Ja => format!("{left} パラメータ {right}"),
            Lang::Ko => format!("{left} 파라미터 {right}"),
            Lang::De => format!("{left} Parameter {right}"),
            Lang::Fr => format!("{left} paramètre {right}"),
            Lang::Es => format!("{left} parámetro {right}"),
        });
    }
    if let Some(rest) = text.strip_prefix("协议仿真器已发送：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("協定模擬器已傳送：{rest}"),
            Lang::En => format!("Protocol frame sent: {rest}"),
            Lang::Ja => format!("プロトコルフレーム送信: {rest}"),
            Lang::Ko => format!("프로토콜 프레임 전송됨: {rest}"),
            Lang::De => format!("Protokoll-Frame gesendet: {rest}"),
            Lang::Fr => format!("Trame protocole envoyée : {rest}"),
            Lang::Es => format!("Trama de protocolo enviada: {rest}"),
        });
    }
    if let Some(rest) = text.strip_prefix("RC522 刷卡触发：") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("RC522 刷卡觸發：{rest}"),
            Lang::En => format!("RC522 card tap: {rest}"),
            Lang::Ja => format!("RC522 カード検出: {rest}"),
            Lang::Ko => format!("RC522 카드 태그: {rest}"),
            Lang::De => format!("RC522 Karte erkannt: {rest}"),
            Lang::Fr => format!("Carte RC522 détectée : {rest}"),
            Lang::Es => format!("Tarjeta RC522 detectada: {rest}"),
        });
    }
    if let Some(rest) = text.strip_prefix("实时采集中 · ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("即時擷取中 · {rest}"),
            Lang::En => format!("Capturing · {rest}"),
            Lang::Ja => format!("収録中 · {rest}"),
            Lang::Ko => format!("캡처 중 · {rest}"),
            Lang::De => format!("Aufnahme · {rest}"),
            Lang::Fr => format!("Capture · {rest}"),
            Lang::Es => format!("Capturando · {rest}"),
        });
    }
    if let Some(rest) = text.strip_prefix("正在请求 ") {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("正在請求 {rest}"),
            Lang::En => format!("Requesting {rest}"),
            Lang::Ja => format!("リクエスト中 {rest}"),
            Lang::Ko => format!("요청 중 {rest}"),
            Lang::De => format!("Anfrage läuft {rest}"),
            Lang::Fr => format!("Requête en cours {rest}"),
            Lang::Es => format!("Solicitando {rest}"),
        });
    }
    // 7) Smart Circuit Lint: "I²C 网络 {name} 缺少上拉电阻"
    if let Some(net) = text.strip_prefix("I²C 网络 ").and_then(|s| s.strip_suffix(" 缺少上拉电阻")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("I²C 網路 {net} 缺少上拉電阻"),
            Lang::En => format!("I²C net {net} is missing a pull-up resistor"),
            Lang::Ja => format!("I²C ネット {net} にプルアップ抵抗がありません"),
            Lang::Ko => format!("I²C 네트 {net}에 풀업 저항이 없습니다"),
            Lang::De => format!("I²C-Netz {net} fehlt ein Pull-Up-Widerstand"),
            Lang::Fr => format!("Le réseau I²C {net} manque de résistance pull-up"),
            Lang::Es => format!("A la red I²C {net} le falta resistencia pull-up"),
        });
    }
    // 8) Smart Circuit Lint: "感性负载 {el} 缺少续流保护二极管"
    if let Some(el) = text.strip_prefix("感性负载 ").and_then(|s| s.strip_suffix(" 缺少续流保护二极管")) {
        return Some(match lang {
            Lang::Zh => text.to_string(),
            Lang::ZhTw => format!("感性負載 {el} 缺少續流保護二極體"),
            Lang::En => format!("Inductive load {el} is missing a flyback diode"),
            Lang::Ja => format!("誘導負荷 {el} にフライバックダイオードがありません"),
            Lang::Ko => format!("유도 부하 {el}에 플라이백 다이오드가 없습니다"),
            Lang::De => format!("Induktive Last {el} hat keine Freilaufdiode"),
            Lang::Fr => format!("La charge inductive {el} manque d'une diode de roue libre"),
            Lang::Es => format!("A la carga inductiva {el} le falta diodo volante"),
        });
    }
    // 9) Smart Circuit Lint: "过压风险：{el}.{pin} (3.3V) 误接到高压网 {net}"
    if let Some(rest) = text.strip_prefix("过压风险：") {
        if let Some((ep, net)) = rest.split_once(" (3.3V) 误接到高压网 ") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("過壓風險：{ep} (3.3V) 誤接到高壓網 {net}"),
                Lang::En => format!("Overvoltage risk: {ep} (3.3V) connected to high-voltage net {net}"),
                Lang::Ja => format!("過電圧警告: {ep} (3.3V) が高圧ネット {net} に接続されています"),
                Lang::Ko => format!("과전압 위험: {ep} (3.3V)가 고전압 네트 {net}에 연결됨"),
                Lang::De => format!("Überspannungsrisiko: {ep} (3,3V) an Hochspannungsnetz {net}"),
                Lang::Fr => format!("Risque de surtension : {ep} (3,3V) relié à {net}"),
                Lang::Es => format!("Riesgo de sobretensión: {ep} (3.3V) conectado a {net}"),
            });
        }
    }
    // 10) Smart Circuit Lint: "电源冲突：网 {name} 存在多个电源输出短接：{list}"
    if let Some(rest) = text.strip_prefix("电源冲突：网 ") {
        if let Some((net, list)) = rest.split_once(" 存在多个电源输出短接：") {
            return Some(match lang {
                Lang::Zh => text.to_string(),
                Lang::ZhTw => format!("電源衝突：網路 {net} 存在多個電源輸出短接：{list}"),
                Lang::En => format!("Power short: net {net} has multiple power outputs shorted: {list}"),
                Lang::Ja => format!("電源短絡: ネット {net} に複数の電源出力が接続: {list}"),
                Lang::Ko => format!("전원 단락: 네트 {net}에 여러 전원 출력이 충돌: {list}"),
                Lang::De => format!("Stromkonflikt: Netz {net} hat mehrere kurzgeschlossene Ausgänge: {list}"),
                Lang::Fr => format!("Court-circuit d'alimentation sur {net} : {list}"),
                Lang::Es => format!("Cortocircuito de alimentación en {net}: {list}"),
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
    if let Some(dyn_msg) = localize_dynamic(lang, text) {
        return dyn_msg;
    }
    let mut out = text.to_string();
    for row in MULTI_PHRASES {
        if out.contains(row.0) {
            out = out.replace(row.0, pick8(lang, row));
        }
    }
    out
}

/// 8 语种通用状态短语替换表（按"长短语优先"匹配，作为 `localize_dynamic` 的兜底）。
pub const MULTI_PHRASES: &[Row8] = &[
    ("（端点手柄可脱线/改接）", "（端點控制點可脫線/改接）", " (endpoint handle: detach/reattach)", "（端点ハンドルで着脱/再接続）", " (끝점 핸들로 분리/재연결)", " (Endpunkt-Griff: lösen/umstecken)", " (poignée : détacher/rattacher)", " (manija: soltar/reconectar)"),
    ("（拖动改走线：拖段/拖拐点，Delete 断开）", "（拖曳改走線：拖段/拖拐點，Delete 中斷）", " (drag segment/corner to reroute; Delete disconnects)", "（線分/角をドラッグで配線変更、Delete で切断）", " (구간/모서리 드래그로 재배선, Delete 해제)", " (Segment/Ecke ziehen; Entf trennt)", " (glisser segment/angle ; Suppr déconnecte)", " (arrastrar segmento/esquina; Supr desconecta)"),
    ("：拖动主干改变走线（分支随主干）", "：拖曳主幹改變走線（分支隨主幹）", ": drag trunk to reroute (branches follow)", ": 幹線をドラッグして配線変更（分岐追従）", ": 간선을 드래그하여 재배선 (분기 추종)", ": Hauptleitung ziehen zum Umleiten", " : glisser le tronc pour rerouter", ": arrastrar troncal para reenrutar"),
    (" 拉线：松在目标引脚上连接（Esc 取消）", " 拉線：放開於目標腳位上連接（Esc 取消）", " wire: release on a target pin to connect (Esc cancels)", " から配線: 接続先ピン上で離して接続（Esc 取消）", " 배선: 대상 핀 위에서 놓아 연결 (Esc 취소)", " verdrahten: auf Zielpin loslassen (Esc abbrechen)", " fil : relâcher sur broche cible (Échap annule)", " cable: soltar en pin destino (Esc cancela)"),
    ("，再点目标引脚", "，再點目標腳位", ", then click target pin", "、接続先ピンをクリック", ", 대상 핀 클릭", ", dann Zielpin klicken", ", puis cliquer sur la broche cible", ", luego clic en el pin destino"),
    ("（文件→返回上级图纸）", "（檔案→返回上級圖紙）", " (File → Go to parent sheet)", "（ファイル→親シートに戻る）", " (파일→상위 시트로 이동)", " (Datei → Zum übergeordneten Blatt)", " (Fichier → Feuille parente)", " (Archivo → Hoja superior)"),
    ("（有自动保存：文件→恢复自动保存）", "（有自動儲存：檔案→恢復自動儲存）", " (autosave available: File → Restore autosave)", "（自動保存あり: ファイル→自動保存を復元）", " (자동 저장 있음: 파일→자동 저장 복원)", " (Autosave vorhanden: Datei → Wiederherstellen)", " (sauvegarde auto : Fichier → Restaurer)", " (autoguardado: Archivo → Restaurar)"),
    ("（建议另存/保存场景）", "（建議另存/儲存場景）", " (save the scene to keep it)", "（変更を保持するには保存してください）", " (변경 사항을 유지하려면 저장하세요)", " (zum Behalten speichern)", " (enregistrez pour conserver)", " (guarde la hoja para conservar)"),
    ("（请跨元件连线）", "（請跨元件連線）", " (wire across components)", "（異なる部品間を配線してください）", " (다른 부품 간에 배선하세요)", " (zwischen Bauteilen verdrahten)", " (câbler entre composants)", " (cablear entre componentes)"),
    ("（X 轴）", "（X 軸）", " (X axis)", "（X 軸）", " (X축)", " (X-Achse)", " (axe X)", " (eje X)"),
    ("重命名连线：输入新网名，回车确认", "重新命名連線：輸入新網名，Enter 確認", "Renaming net: type a name, Enter to confirm", "ネット名変更: 名前を入力し Enter で確定", "네트 이름 바꾸기: 새 이름 입력 후 Enter", "Netz umbenennen: Name eingeben, Enter bestätigen", "Renommer le réseau : saisir puis Entrée", "Renombrar red: escribir nombre y Enter"),
    ("同一元件内两引脚相连：暂不支持", "同一元件內兩腳位相連：暫不支援", "Pins on the same component are not supported", "同一部品内のピン接続は未対応です", "같은 부품 내 핀 연결은 지원되지 않습니다", "Pins desselben Bauteils nicht unterstützt", "Broches du même composant non prises en charge", "Pines del mismo componente no soportados"),
    ("没有 circuit-trace：先跑 `zs test <case> --circuit-trace <file>`", "沒有 circuit-trace：先執行 `zs test <case> --circuit-trace <file>`", "No circuit-trace: run `zs test <case> --circuit-trace <file>` first", "circuit-trace なし: 先に `zs test <case> --circuit-trace <file>` を実行", "circuit-trace 없음: 먼저 `zs test <case> --circuit-trace <file>` 실행", "Kein circuit-trace: zuerst `zs test <case> --circuit-trace <file>` ausführen", "Pas de circuit-trace : lancez `zs test <case> --circuit-trace <file>`", "Sin circuit-trace: ejecute `zs test <case> --circuit-trace <file>` primero"),
    ("连线已取消（点引脚开始）", "連線已取消（點腳位開始）", "Wire canceled (click a pin to start)", "配線をキャンセルしました（ピンをクリックで開始）", "배선 취소됨 (핀 클릭으로 시작)", "Verdrahtung abgebrochen (Pin zum Starten klicken)", "Câblage annulé (cliquer une broche)", "Cableado cancelado (clic en un pin)"),
    ("未落在引脚上：未连线", "未落在腳位上：未連線", "Not on a pin: not connected", "ピン外のため未接続", "핀 위가 아님: 연결 안 됨", "Nicht auf Pin: nicht verbunden", "Hors broche : non connecté", "Fuera de pin: sin conectar"),
    ("端点回到原引脚：无变化", "端點回到原腳位：無變化", "Endpoint back on original pin: no change", "元のピンに戻りました: 変更なし", "원래 핀으로 돌아감: 변경 없음", "Endpunkt am Originalpin: keine Änderung", "Extrémité revenue sur broche d'origine : inchangé", "Extremo en pin original: sin cambios"),
    ("已从自动保存恢复", "已從自動儲存恢復", "Restored from autosave", "自動保存から復元しました", "자동 저장에서 복원됨", "Aus Autosave wiederhergestellt", "Restauré depuis sauvegarde auto", "Restaurado desde autoguardado"),
    ("没有可恢复的自动保存", "沒有可恢復的自動儲存", "No autosave to restore", "復元できる自動保存がありません", "복원할 자동 저장이 없습니다", "Kein Autosave zum Wiederherstellen", "Aucune sauvegarde auto à restaurer", "Sin autoguardado para restaurar"),
    ("先选中一条线，再放网络标签", "先選取一條線，再放網路標籤", "Select a wire, then place a net label", "配線を選択してからネットラベルを配置してください", "배선을 먼저 선택한 후 네트 라벨을 배치하세요", "Zuerst Leitung auswählen, dann Netzlabel platzieren", "Sélectionnez un fil avant de placer une étiquette", "Seleccione un cable antes de colocar etiqueta"),
    ("先选中元件再镜像", "先選取元件再鏡像", "Select elements before mirroring", "先に部品を選択してから反転してください", "대칭할 부품을 먼저 선택하세요", "Zuerst Bauteile zum Spiegeln auswählen", "Sélectionnez des composants avant le miroir", "Seleccione componentes antes de reflejar"),
    ("已镜像选中元件", "已鏡像選取元件", "Mirrored selection", "選択部品を反転しました", "선택한 부품 대칭됨", "Auswahl gespiegelt", "Sélection inversée", "Selección reflejada"),
    ("对齐需要至少选中 2 个元件", "對齊需要至少選取 2 個元件", "Align needs at least 2 elements", "整列には2個以上の部品選択が必要です", "정렬하려면 2개 이상의 부품을 선택하세요", "Ausrichten erfordert mindestens 2 Bauteile", "Aligner nécessite au moins 2 composants", "Alinear requiere al menos 2 componentes"),
    ("分布需要至少选中 3 个元件", "分佈需要至少選取 3 個元件", "Distribute needs at least 3 elements", "均等配置には3個以上の部品選択が必要です", "분배하려면 3개 이상의 부품을 선택하세요", "Verteilen erfordert mindestens 3 Bauteile", "Répartir nécessite au moins 3 composants", "Distribuir requiere al menos 3 componentes"),
    ("自动布线：没有可布的网", "自動佈線：沒有可佈的網路", "Auto-route: no routable nets", "自動配線: 配線可能なネットがありません", "자동 배선: 배선할 네트 없음", "Auto-Routing: keine routbaren Netze", "Routage auto : aucun réseau routable", "Autorruteo: sin redes enrutables"),
    ("网名不能为空", "網名不能為空", "Net name cannot be empty", "ネット名は空にできません", "네트 이름은 비워 둘 수 없습니다", "Netzname darf nicht leer sein", "Le nom de réseau ne peut pas être vide", "El nombre de red no puede estar vacío"),
    (" · 输入缓冲：", " · 輸入緩衝：", " · buffer: ", " · 入力バッファ: ", " · 입력 버퍼: ", " · Puffer: ", " · tampon : ", " · búfer: "),
    ("· 输入缓冲：", "· 輸入緩衝：", "· buffer: ", "· 入力バッファ: ", "· 입력 버퍼: ", "· Puffer: ", "· tampon : ", "· búfer: "),
    ("键盘按下 ", "鍵盤按下 ", "Key pressed ", "キー押下 ", "키 입력 ", "Taste gedrückt ", "Touche pressée ", "Tecla pulsada "),
    ("curl 执行失败：", "curl 執行失敗：", "curl failed: ", "curl 実行失敗: ", "curl 실행 실패: ", "curl fehlgeschlagen: ", "échec curl : ", "error de curl: "),
    ("读取失败：", "讀取失敗：", "Read failed: ", "読込失敗: ", "읽기 실패: ", "Lesen fehlgeschlagen: ", "Échec lecture : ", "Error de lectura: "),
    ("连接失败：", "連線失敗：", "Connection failed: ", "接続失敗: ", "연결 실패: ", "Verbindung fehlgeschlagen: ", "Échec connexion : ", "Error de conexión: "),
    ("响应：", "回應：", "Response: ", "応答: ", "응답: ", "Antwort: ", "Réponse : ", "Respuesta: "),
    ("已加载 ", "已載入 ", "Loaded ", "読込済み ", "로드됨 ", "Geladen ", "Chargé ", "Cargado "),
    ("仿真通过", "模擬通過", "simulation passed", "シミュレーション合格", "시뮬레이션 통과", "Simulation bestanden", "simulation réussie", "simulación aprobada"),
    ("电路已求解（该架构离线联合仿真待接）", "電路已求解（該架構離線聯合模擬待接）", "circuit solved (offline cosim pending for this arch)", "回路求解完了（このアーキの協調模擬は準備中）", "회로 해석 완료 (이 아키텍처 오프라인 공동 시뮬레이션 대기 중)", "Schaltung gelöst (Offline-Cosim für diese Architektur ausstehend)", "circuit résolu (cosim hors ligne en attente pour cette archi)", "circuito resuelto (cosimulación sin conexión pendiente)"),
    ("电路已求解", "電路已求解", "circuit solved", "回路求解完了", "회로 해석 완료", "Schaltung gelöst", "circuit résolu", "circuito resuelto"),
    ("请确认固件格式与芯片型号匹配", "請確認韌體格式與晶片型號匹配", "check firmware format and MCU model", "ファームウェア形式と MCU 型番を確認してください", "펌웨어 형식과 MCU 모델을 확인하세요", "Firmware-Format und MCU-Modell prüfen", "vérifiez le format firmware et le modèle MCU", "compruebe formato de firmware y modelo MCU"),
    ("请确认 ", "請確認 ", "check ", "確認: ", "확인: ", "prüfen: ", "vérifier : ", "comprobar: "),
    (" 格式正确（.hex/.bin/.elf）", " 格式正確（.hex/.bin/.elf）", " format (.hex/.bin/.elf)", " 形式 (.hex/.bin/.elf)", " 형식 (.hex/.bin/.elf)", " Format (.hex/.bin/.elf)", " format (.hex/.bin/.elf)", " formato (.hex/.bin/.elf)"),
    ("请先上传固件文件（.hex / .bin / .elf）", "請先上傳韌體檔案（.hex / .bin / .elf）", "Upload a firmware file (.hex / .bin / .elf) first", "先にファームウェア (.hex / .bin / .elf) をアップロードしてください", "먼저 펌웨어 파일(.hex / .bin / .elf)을 업로드하세요", "Zuerst Firmware-Datei (.hex / .bin / .elf) hochladen", "Chargez d'abord un fichier firmware (.hex / .bin / .elf)", "Cargue primero un archivo de firmware (.hex / .bin / .elf)"),
    ("已停止仿真", "已停止模擬", "Simulation stopped", "シミュレーションを停止しました", "시뮬레이션 중지됨", "Simulation gestoppt", "Simulation arrêtée", "Simulación detenida"),
    ("亿指令", "億指令", "00M insns", "億命令", "억 명령", "00M Instr.", "00M instr.", "00M instr."),
    ("万指令", "萬指令", "0k insns", "万命令", "만 명령", "0k Instr.", "0k instr.", "0k instr."),
    (" 指令", " 指令", " insns", " 命令", " 명령", " Instr.", " instr.", " instr."),
    ("写出仿真网表失败：", "寫出模擬網表失敗：", "Failed to write simulation netlist: ", "模擬ネットリスト書出失敗: ", "시뮬레이션 넷리스트 쓰기 실패: ", "Simulations-Netzliste konnte nicht geschrieben werden: ", "Échec écriture netlist simulation : ", "Error al escribir netlist de simulación: "),
    (" 条指令 · ", " 條指令 · ", " instructions · ", " 命令 · ", " 명령어 · ", " Befehle · ", " instructions · ", " instrucciones · "),
    (" · 求解 ", " · 求解 ", " · solved ", " · 求解 ", " · 해석 ", " · gelöst ", " · résolu ", " · resuelto "),
    (" 次", " 次", " time(s)", " 回", " 회", " Mal", " fois", " vez/veces"),
    ("已删除 ", "已刪除 ", "Deleted ", "削除済み ", "삭제됨 ", "Gelöscht ", "Supprimé ", "Eliminado "),
    ("（拖拽移动 · 按 E 编辑）", "（拖曳移動 · 按 E 編輯）", " (drag to move · E to edit)", "（ドラッグ移動 · E で編集）", " (드래그 이동 · E 편집)", " (ziehen · E bearbeiten)", " (glisser · E éditer)", " (arrastrar · E editar)"),
    ("选择 IC/NFC 卡片测试数据文件 (.json/.csv/.txt)", "選擇 IC/NFC 卡片測試資料檔案 (.json/.csv/.txt)", "Choose IC/NFC card test data (.json/.csv/.txt)", "IC/NFC カードテストデータを選択 (.json/.csv/.txt)", "IC/NFC 카드 테스트 데이터 선택 (.json/.csv/.txt)", "IC/NFC-Kartentestdaten wählen (.json/.csv/.txt)", "Choisir fichier de test carte IC/NFC (.json/.csv/.txt)", "Elegir datos de tarjeta IC/NFC (.json/.csv/.txt)"),
    ("张 IC/NFC 卡片测试数据", "張 IC/NFC 卡片測試資料", " IC/NFC test cards", " 枚の IC/NFC テストカード", "장 IC/NFC 테스트 카드", " IC/NFC-Testkarten", " cartes test IC/NFC", " tarjetas de prueba IC/NFC"),
    ("网络标签 ", "網路標籤 ", " net label ", " ネットラベル ", " 네트 라벨 ", " Netzlabel ", " étiquette réseau ", " etiqueta de red "),
    ("全局", "全域", "global", "グローバル", "전역", "global", "global", "global"),
    ("本地", "本地", "local", "ローカル", "로컬", "lokal", "local", "local"),
    ("简体中文", "簡體中文", "Simplified Chinese", "簡体字中国語", "중국어 간체", "Chinesisch (vereinfacht)", "Chinois simplifié", "Chino simplificado"),
    ("繁體中文", "繁體中文", "Traditional Chinese", "繁体字中国語", "중국어 번체", "Chinesisch (traditionell)", "Chinois traditionnel", "Chino tradicional"),
    ("日本語", "日本語", "Japanese", "日本語", "일본어", "Japanisch", "Japonais", "Japonés"),
    ("剪贴板 JSON 解析失败：", "剪貼簿 JSON 解析失敗：", "Clipboard JSON parse error: ", "クリップボード JSON 解析エラー: ", "클립보드 JSON 구문 분석 실패: ", "Zwischenablage-JSON-Fehler: ", "Erreur JSON du presse-papiers : ", "Error al analizar JSON del portapapeles: "),
    ("不支持的剪贴板格式：", "不支援的剪貼簿格式：", "Unsupported clipboard format: ", "未対応のクリップボード形式: ", "지원되지 않는 클립보드 형식: ", "Nicht unterstütztes Zwischenablageformat: ", "Format de presse-papiers non pris en charge : ", "Formato de portapapeles no compatible: "),
    ("已放置电源/地", "已放置電源/地", "Placed power/GND", "電源/GND を配置しました", "전원/접지 배치됨", "Strom/Masse platziert", "Alimentation/Masse placée", "Alimentación/Tierra colocada"),
    ("导入元器件包失败", "匯入元件包失敗", "Failed to import component package", "部品パッケージのインポート失敗", "부품 패키지 가져오기 실패", "Import des Bauteilpakets fehlgeschlagen", "Échec de l'import du paquet", "Error al importar paquete"),
    ("导入 KiCad 失败", "匯入 KiCad 失敗", "Failed to import KiCad", "KiCad インポート失敗", "KiCad 가져오기 실패", "KiCad-Import fehlgeschlagen", "Échec d'import KiCad", "Error al importar KiCad"),
    ("导入立创EDA 失败", "匯入立創EDA 失敗", "Failed to import EasyEDA", "EasyEDA インポート失敗", "EasyEDA 가져오기 실패", "EasyEDA-Import fehlgeschlagen", "Échec d'import EasyEDA", "Error al importar EasyEDA"),
    ("已重新加载器件库", "已重新載入元件庫", "Component library reloaded", "部品ライブラリを再読込しました", "부품 라이브러리를 새로고침했습니다", "Bauteilbibliothek neu geladen", "Bibliothèque rechargée", "Biblioteca recargada"),
    ("已导入元器件包", "已匯入元件包", "Imported component package", "部品パッケージをインポートしました", "부품 패키지를 가져왔습니다", "Bauteilpaket importiert", "Paquet importé", "Paquete importado"),
    ("已导入 KiCad", "已匯入 KiCad", "Imported KiCad", "KiCad をインポートしました", "KiCad를 가져왔습니다", "KiCad importiert", "KiCad importé", "KiCad importado"),
    ("已导入立创EDA", "已匯入立創EDA", "Imported EasyEDA", "EasyEDA をインポートしました", "EasyEDA를 가져왔습니다", "EasyEDA importiert", "EasyEDA importé", "EasyEDA importado"),
    ("粘贴失败", "貼上失敗", "Paste failed", "貼り付け失敗", "붙여넣기 실패", "Einfügen fehlgeschlagen", "Échec du collage", "Error al pegar"),
    ("已放置", "已放置", "Placed ", "配置 ", "배치 ", "Platziert ", "Placé ", "Colocado "),
    ("从 ", "從 ", "From ", "", "", "Von ", "Depuis ", "Desde "),
];

/// 英文短语替换表（向后兼容保留导出；`localize()` 内部统一走 `MULTI_PHRASES`）。
#[allow(dead_code)]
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
    ("已导出网表 ", "Exported netlist "),
    ("已放置 ", "Placed "),
    ("网名不能为空", "Net name cannot be empty"),
];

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
    fn all_8_languages_cover_shortcuts_and_dict() {
        for s in SHORTCUTS {
            assert!(DICT.iter().any(|r| r.0 == s.action), "快捷键 {:?} 不在 DICT 中", s.action);
            assert!(DICT.iter().any(|r| r.0 == s.group), "快捷键分组 {:?} 不在 DICT 中", s.group);
            for lang in Lang::ALL.iter().copied() {
                let got = t(lang, s.action);
                if !matches!(lang, Lang::Zh | Lang::ZhTw) {
                    assert_ne!(got, s.action, "快捷键 {:?} 缺少 {:?} 翻译", s.action, lang);
                }
                assert!(!got.is_empty());
                let grp = t(lang, s.group);
                if !matches!(lang, Lang::Zh | Lang::ZhTw) {
                    assert_ne!(grp, s.group, "快捷键分组 {:?} 缺少 {:?} 翻译", s.group, lang);
                }
                assert!(!grp.is_empty());
            }
        }
        for row in DICT {
            assert!(!row.0.is_empty() && !row.1.is_empty() && !row.2.is_empty() && !row.3.is_empty());
            assert!(!row.4.is_empty() && !row.5.is_empty() && !row.6.is_empty() && !row.7.is_empty());
        }
    }

    #[test]
    fn zh_is_identity() {
        assert_eq!(t(Lang::Zh, "保存"), "保存");
        assert_eq!(t(Lang::En, "保存"), "Save");
        assert_eq!(t(Lang::En, "不存在的词"), "不存在的词");
    }
}

#[cfg(test)]
mod localize_tests {
    use super::*;

    #[test]
    fn message_phrases_translate_dynamic_status() {
        assert_eq!(localize(Lang::En, "已导出网表 /tmp/a.znet.json"), "Exported netlist /tmp/a.znet.json");
        assert_eq!(localize(Lang::En, "已放置 R3"), "Placed R3");
        assert_eq!(localize(Lang::En, "网名不能为空"), "Net name cannot be empty");
        assert_eq!(localize(Lang::En, "组件包 6 个 · 场景已加载"), "Packages 6 · scene loaded");
        assert_eq!(localize(Lang::Zh, "已放置 R3"), "已放置 R3");
    }

    #[test]
    fn chrome_keys_have_english() {
        for key in [
            "原理图编辑器", "旋转", "亮度", "参数", "无问题", "组件包", "场景已加载",
            "右键网络 → 添加探针，波形显示在这里", "未选中元件", "已选中", "宽度", "高度", "子图", "标签", "总线",
            "事件:", "样本", "窗口", "事件驱动", "选中", "条连线", "未保存",
            // Milestone D 新增界面词条
            "导入 KiCad…", "导入立创EDA…", "导入元器件包…", "重新加载器件库",
            "复制 (JSON)", "粘贴", "导入", "重载", "发送", "忽略", "展开全部", "收起",
            "全部", "仅错误", "仅警告", "恢复已忽略", "双游标", "游标A", "游标B", "放置电源/地",
        ] {
            for lang in Lang::ALL.iter().copied() {
                let got = t(lang, key);
                assert!(!got.is_empty());
                if matches!(lang, Lang::En | Lang::De | Lang::Fr | Lang::Es) {
                    assert!(!has_cjk(&got), "语种 {:?} 词条含 CJK：{key} -> {got}", lang);
                }
            }
        }
    }

    /// 汉字/CJK 标点检测：英文及欧语模式的产物里不应再出现。
    fn has_cjk(s: &str) -> bool {
        s.chars().any(|c| matches!(c, '\u{3000}'..='\u{303f}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
    }

    /// `src/app/input.rs` 里写进 `self.status` 的每一条文案。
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

    /// 菜单栏 / 右键菜单 / 面板标题：这些走 `t()` 精确查表。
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
        assert_eq!(t(Lang::Zh, "中文"), "中文");
        assert_eq!(t(Lang::En, "中文"), "Chinese");
        assert_eq!(t(Lang::En, "English"), "English");
    }

    /// 带动态参数的状态文案：整句过 `localize` 后必须整句英文，且 8 语种全翻译。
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
            ("已复制 3 个元件到剪贴板", "Copied 3 component(s) to clipboard"),
            ("已粘贴 2 个元件", "Pasted 2 component(s)"),
        ];
        for (zh, want) in cases {
            let got = localize(Lang::En, zh);
            assert_eq!(got, *want, "动态状态英文不对：{zh}");
            assert!(!has_cjk(&got), "英文模式仍残留中文：{got}");
        }
    }

    #[test]
    fn dynamic_status_messages_localized_for_all_8_languages() {
        let samples = [
            ("移动主干 N1 → 40，推开 2 条相邻走线", "N1"),
            ("选中连线 VCC（拖动改走线：拖段/拖拐点，Delete 断开）", "VCC"),
            ("已放置全局网络标签 GND", "GND"),
            ("已复制 3 个元件到剪贴板", "3"),
            ("已粘贴 2 个元件", "2"),
            ("A* 自动布线完成：4 条，1 条失败", "4"),
            ("已导出网表 /tmp/out.znet.json", "/tmp/out.znet.json"),
            ("固件仿真完成：1200 条指令 · 500 µs", "1200"),
            ("组件包 93 个 · 场景已加载", "93"),
            ("已重命名 N1 → CLK", "CLK"),
            ("已重新加载器件库", ""),
            ("已重新加载器件库 (93)", "93"),
            ("已导入元器件包 wasm-plugin-template", "wasm-plugin-template"),
            ("导入元器件包失败: missing component.yaml", "missing component.yaml"),
            ("已导入 KiCad circuit.kicad_sch", "circuit.kicad_sch"),
            ("导入 KiCad 失败: invalid s-exp", "invalid s-exp"),
            ("已导入立创EDA circuit.easyeda.json", "circuit.easyeda.json"),
            ("导入立创EDA 失败: invalid json", "invalid json"),
            ("已放置电源/地 GND", "GND"),
            ("粘贴失败: 剪贴板 JSON 解析失败：EOF", "EOF"),
            ("不支持的剪贴板格式：legacy/0", "legacy/0"),
            ("已导入 KiCad", ""),
        ];
        for (msg, token) in samples {
            for lang in Lang::ALL.iter().copied() {
                let out = localize(lang, msg);
                assert!(!out.is_empty());
                if !token.is_empty() {
                    assert!(out.contains(token), "语种 {:?} 丢失动态参数 {token}: {msg} -> {out}", lang);
                }
                if lang != Lang::Zh {
                    assert_ne!(out, msg, "语种 {:?} 未翻译动态消息: {msg}", lang);
                }
                if matches!(lang, Lang::En | Lang::De | Lang::Fr | Lang::Es) {
                    assert!(!has_cjk(&out), "语种 {:?} 仍残留 CJK: {msg} -> {out}", lang);
                }
            }
        }
    }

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
            for lang in Lang::ALL.iter().copied() {
                let lbl = param_label(lang, key, "");
                assert!(!lbl.is_empty(), "参数 {key} 在 {:?} 为空", lang);
                if matches!(lang, Lang::Zh | Lang::ZhTw) {
                    assert!(has_cjk(&lbl), "参数 {key} 缺中文：{lbl}");
                } else if matches!(lang, Lang::En | Lang::De | Lang::Fr | Lang::Es) {
                    assert!(!has_cjk(&lbl), "参数 {key} 在 {:?} 含中文：{lbl}", lang);
                }
            }
        }

        assert_eq!(pin_label(Lang::Zh, "anode"), "anode（阳极）");
        assert_eq!(pin_label(Lang::En, "anode"), "anode");
        assert_eq!(pin_label(Lang::Zh, "P3.4"), "P3.4");
    }

    #[test]
    fn all_packages_and_mcus_have_8_language_component_names() {
        let lib = crate::model::Library::load(&crate::paths::roots());
        assert!(lib.packages.len() >= 93, "器件库数量异常: {}", lib.packages.len());
        for pkg in &lib.packages {
            for lang in Lang::ALL.iter().copied() {
                let by_id = component_name(lang, &pkg.id, &pkg.name, pkg.name_zh.as_deref());
                let by_dir = component_name(lang, &pkg.dir, &pkg.dir, None);
                assert!(!by_id.is_empty(), "{} 语种 {:?} 名称为空", pkg.id, lang);
                assert!(!by_dir.is_empty(), "{} 语种 {:?} 目录名查找为空", pkg.dir, lang);
                if matches!(lang, Lang::En | Lang::De | Lang::Fr | Lang::Es) {
                    assert!(!has_cjk(&by_id), "{} 语种 {:?} 含 CJK: {by_id}", pkg.id, lang);
                    assert!(!has_cjk(&by_dir), "{} 语种 {:?} 含 CJK: {by_dir}", pkg.dir, lang);
                }
                if matches!(lang, Lang::Ja | Lang::Ko) {
                    assert_ne!(by_dir, pkg.dir, "{} 语种 {:?} 未本地化目录名", pkg.dir, lang);
                }
            }
        }
        // WASM 示例插件模板
        for lang in Lang::ALL.iter().copied() {
            let w = component_name(lang, "plugin.wasm_comparator", "WASM Voltage Comparator", Some("WASM 电压比较器"));
            assert!(!w.is_empty());
            if matches!(lang, Lang::En | Lang::De | Lang::Fr | Lang::Es) {
                assert!(!has_cjk(&w));
            }
        }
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
