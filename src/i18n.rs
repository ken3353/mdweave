use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) enum Lang {
    En,
    ZhTw,
    ZhCn,
    Ja,
    Ko,
    De,
    Fr,
    Es,
}

impl Lang {
    pub(crate) const ALL: &'static [Lang] = &[
        Lang::En,
        Lang::ZhTw,
        Lang::ZhCn,
        Lang::Ja,
        Lang::Ko,
        Lang::De,
        Lang::Fr,
        Lang::Es,
    ];

    #[must_use]
    pub(crate) fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhTw => "繁體中文",
            Self::ZhCn => "简体中文",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::Es => "Español",
        }
    }

    fn from_code(code: &str) -> Lang {
        let normalized = code
            .trim()
            .split(['.', '@', ':'])
            .next()
            .unwrap_or("")
            .replace('_', "-")
            .to_ascii_lowercase();
        let mut parts = normalized.split('-');
        match parts.next().unwrap_or("") {
            "zh" => {
                if parts.clone().any(|part| part == "hant") {
                    Self::ZhTw
                } else if parts.clone().any(|part| part == "hans") {
                    Self::ZhCn
                } else if parts.any(|part| matches!(part, "tw" | "hk" | "mo")) {
                    Self::ZhTw
                } else {
                    Self::ZhCn
                }
            }
            "ja" => Self::Ja,
            "ko" => Self::Ko,
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            _ => Self::En,
        }
    }

    #[must_use]
    pub(crate) fn detect_system() -> Lang {
        language_from_environment(|name| std::env::var(name).ok()).unwrap_or_else(|| {
            sys_locale::get_locale().map_or(Lang::En, |locale| Lang::from_code(&locale))
        })
    }
}

fn language_from_environment(mut get: impl FnMut(&str) -> Option<String>) -> Option<Lang> {
    #[cfg(unix)]
    const VARIABLES: &[&str] = &["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"];
    #[cfg(not(unix))]
    const VARIABLES: &[&str] = &["LANG", "LC_ALL", "LANGUAGE"];

    VARIABLES
        .iter()
        .filter_map(|name| get(name))
        .find(|value| !value.trim().is_empty())
        .map(|value| Lang::from_code(&value))
}

#[must_use]
#[expect(clippy::too_many_lines)]
pub(crate) fn tr(lang: Lang, key: &str) -> &'static str {
    let row = match key {
        "menu.file" => ["File", "檔案", "文件", "ファイル", "파일", "Datei", "Fichier", "Archivo"],
        "menu.main" => ["Menu", "選單", "菜单", "メニュー", "메뉴", "Menü", "Menu", "Menú"],
        "menu.edit" => ["Edit", "編輯", "编辑", "編集", "편집", "Bearbeiten", "Édition", "Editar"],
        "menu.view" => ["View", "檢視", "视图", "表示", "보기", "Ansicht", "Affichage", "Ver"],
        "menu.language" => ["Language", "語言", "语言", "言語", "언어", "Sprache", "Langue", "Idioma"],
        "lang.system" => ["System default", "跟隨系統", "跟随系统", "システムに従う", "시스템 설정 따르기", "Systemstandard", "Langue du système", "Idioma del sistema"],
        "menu.theme" => ["Theme", "佈景主題", "主题", "テーマ", "테마", "Design", "Thème", "Tema"],
        "menu.font" => ["Font", "字體", "字体", "フォント", "글꼴", "Schrift", "Police", "Fuente"],
        "font.size" => ["Font Size", "字體大小", "字体大小", "フォントサイズ", "글꼴 크기", "Schriftgröße", "Taille de police", "Tamaño de fuente"],
        "font.default" => if cfg!(windows) {
            ["Default (Consolas)", "預設（Consolas）", "默认（Consolas）", "既定（Consolas）", "기본값 (Consolas)", "Standard (Consolas)", "Par défaut (Consolas)", "Predeterminada (Consolas)"]
        } else {
            ["Platform default", "平台預設", "平台默认", "プラットフォームの既定", "플랫폼 기본값", "Plattformstandard", "Police par défaut du système", "Fuente predeterminada del sistema"]
        },
        "menu.help" => ["Help", "說明", "帮助", "ヘルプ", "도움말", "Hilfe", "Aide", "Ayuda"],
        "file.new" => ["New", "新增", "新建", "新規作成", "새로 만들기", "Neu", "Nouveau", "Nuevo"],
        "file.close_tab" => ["Close Tab", "關閉分頁", "关闭标签页", "タブを閉じる", "탭 닫기", "Tab schließen", "Fermer l’onglet", "Cerrar pestaña"],
        "tab.next" => ["Next Tab", "下一個分頁", "下一个标签页", "次のタブ", "다음 탭", "Nächster Tab", "Onglet suivant", "Pestaña siguiente"],
        "tab.previous" => ["Previous Tab", "上一個分頁", "上一个标签页", "前のタブ", "이전 탭", "Vorheriger Tab", "Onglet précédent", "Pestaña anterior"],
        "tab.close_others" => ["Close Others", "關閉其他分頁", "关闭其他标签页", "他のタブを閉じる", "다른 탭 닫기", "Andere Tabs schließen", "Fermer les autres onglets", "Cerrar las demás pestañas"],
        "tab.close_right" => ["Close Tabs to the Right", "關閉右側分頁", "关闭右侧标签页", "右側のタブを閉じる", "오른쪽 탭 닫기", "Tabs rechts schließen", "Fermer les onglets à droite", "Cerrar pestañas a la derecha"],
        "tab.close_all" => ["Close All", "關閉所有分頁", "关闭所有标签页", "すべてのタブを閉じる", "모든 탭 닫기", "Alle Tabs schließen", "Fermer tous les onglets", "Cerrar todas las pestañas"],
        "file.open" => ["Open…", "開啟…", "打开…", "開く…", "열기…", "Öffnen…", "Ouvrir…", "Abrir…"],
        "file.save" | "dialog.save" => {
            ["Save", "儲存", "保存", "保存", "저장", "Speichern", "Enregistrer", "Guardar"]
        }
        "file.export" => ["Export", "匯出", "导出", "エクスポート", "내보내기", "Exportieren", "Exporter", "Exportar"],
        "file.save_as" => ["Save As…", "另存新檔…", "另存为…", "名前を付けて保存…", "다른 이름으로 저장…", "Speichern unter…", "Enregistrer sous…", "Guardar como…"],
        "file.quit" => ["Quit", "結束", "退出", "終了", "종료", "Beenden", "Quitter", "Salir"],
        "edit.undo" => ["Undo", "復原", "撤销", "元に戻す", "실행 취소", "Rückgängig", "Annuler", "Deshacer"],
        "edit.redo" => ["Redo", "重做", "重做", "やり直す", "다시 실행", "Wiederholen", "Rétablir", "Rehacer"],
        "edit.cut" => ["Cut", "剪下", "剪切", "切り取り", "잘라내기", "Ausschneiden", "Couper", "Cortar"],
        "edit.copy" => ["Copy", "複製", "复制", "コピー", "복사", "Kopieren", "Copier", "Copiar"],
        "edit.paste" => ["Paste", "貼上", "粘贴", "貼り付け", "붙여넣기", "Einfügen", "Coller", "Pegar"],
        "edit.select_all" => ["Select All", "全選", "全选", "すべて選択", "모두 선택", "Alles auswählen", "Tout sélectionner", "Seleccionar todo"],
        "edit.bold" => ["Bold", "粗體", "粗体", "太字", "굵게", "Fett", "Gras", "Negrita"],
        "edit.italic" => ["Italic", "斜體", "斜体", "斜体", "기울임꼴", "Kursiv", "Italique", "Cursiva"],
        "edit.heading" => ["Heading", "標題", "标题", "見出し", "제목", "Überschrift", "Titre", "Encabezado"],
        "edit.code" => ["Code", "程式碼", "代码", "コード", "코드", "Code", "Code", "Código"],
        "edit.link" => ["Link", "連結", "链接", "リンク", "링크", "Link", "Lien", "Enlace"],
        "view.mode_edit" => ["Edit Mode", "編輯模式", "编辑模式", "編集モード", "편집 모드", "Bearbeitungsmodus", "Mode édition", "Modo de edición"],
        "view.mode_preview" => ["Preview Mode", "預覽模式", "预览模式", "プレビューモード", "미리 보기 모드", "Vorschaumodus", "Mode aperçu", "Modo de vista previa"],
        "view.mode_split" => ["Split Mode", "分割模式", "分屏模式", "分割モード", "분할 모드", "Geteilte Ansicht", "Vue partagée", "Vista dividida"],
        "view.mode_hybrid" => ["Hybrid / Live Preview", "混合／即時預覽", "混合／实时预览", "ハイブリッド／ライブプレビュー", "하이브리드 / 실시간 미리 보기", "Hybrid / Live-Vorschau", "Hybride / Aperçu en direct", "Híbrido / Vista previa en vivo"],
        "view.sync_scroll" => ["Sync Scrolling", "同步捲動", "同步滚动", "スクロールを同期", "스크롤 동기화", "Synchron scrollen", "Synchroniser le défilement", "Sincronizar desplazamiento"],
        "view.word_wrap" => ["Word Wrap", "自動換行", "自动换行", "行の折り返し", "자동 줄 바꿈", "Zeilenumbruch", "Retour à la ligne automatique", "Ajuste de línea"],
        "view.line_numbers" => ["Line Numbers", "行號", "行号", "行番号", "줄 번호", "Zeilennummern", "Numéros de ligne", "Números de línea"],
        "view.ruler" => ["Ruler", "尺規", "标尺", "ルーラー", "눈금자", "Lineal", "Règle", "Regla"],
        "view.wrap_auto" => ["Reset to Automatic Width", "重設為自動寬度", "重置为自动宽度", "幅を自動に戻す", "자동 너비로 초기화", "Automatische Breite wiederherstellen", "Rétablir la largeur automatique", "Restablecer ancho automático"],
        "ruler.hint" => [
            "Drag to set the wrap column. Right-click to reset to automatic width.",
            "拖曳設定換行欄位；按右鍵可重設為自動寬度。",
            "拖动设置换行列；右键可重置为自动宽度。",
            "ドラッグで折り返し位置を設定。右クリックで幅を自動に戻します。",
            "드래그하여 줄 바꿈 열을 설정합니다. 오른쪽 클릭으로 자동 너비로 초기화합니다.",
            "Ziehen, um die Umbruchspalte festzulegen. Rechtsklick stellt die automatische Breite wieder her.",
            "Faites glisser pour définir la colonne de retour à la ligne. Clic droit pour rétablir la largeur automatique.",
            "Arrastra para definir la columna de ajuste. Clic derecho para restablecer el ancho automático."],
        "view.zoom_in" => ["Zoom In", "放大", "放大", "拡大", "확대", "Vergrößern", "Zoom avant", "Acercar"],
        "view.zoom_out" => ["Zoom Out", "縮小", "缩小", "縮小", "축소", "Verkleinern", "Zoom arrière", "Alejar"],
        "view.zoom_reset" => ["Reset Zoom", "重設縮放", "重置缩放", "拡大率をリセット", "확대/축소 초기화", "Zoom zurücksetzen", "Réinitialiser le zoom", "Restablecer zoom"],
        "view.encoding" => ["Encoding", "字元編碼", "字符编码", "文字コード", "문자 인코딩", "Zeichenkodierung", "Encodage", "Codificación"],
        "encoding.reopen" => ["Reopen with Encoding", "以指定編碼重新開啟", "以指定编码重新打开", "指定した文字コードで開き直す", "지정 인코딩으로 다시 열기", "Mit Kodierung neu öffnen", "Rouvrir avec l’encodage", "Reabrir con codificación"],
        "encoding.save" => ["Save with Encoding", "以指定編碼儲存", "以指定编码保存", "指定した文字コードで保存", "지정 인코딩으로 저장", "Mit Kodierung speichern", "Enregistrer avec l’encodage", "Guardar con codificación"],
        "mode.edit" => ["Edit", "編輯", "编辑", "編集", "편집", "Bearbeiten", "Édition", "Edición"],
        "mode.preview" => ["Preview", "預覽", "预览", "プレビュー", "미리 보기", "Vorschau", "Aperçu", "Vista previa"],
        "mode.split" => ["Split", "分割", "分屏", "分割", "분할", "Geteilt", "Partagé", "Dividida"],
        "mode.hybrid" => ["Hybrid", "混合", "混合", "ハイブリッド", "하이브리드", "Hybrid", "Hybride", "Híbrido"],
        "status.selected" => ["Selected", "已選取", "已选取", "選択中", "선택됨", "Markiert", "Sélection", "Seleccionados"],
        "status.chars" => ["Characters", "字元數", "字符数", "文字数", "문자 수", "Zeichen", "Caractères", "Caracteres"],
        "status.lines" => ["Lines", "行數", "行数", "行数", "줄 수", "Zeilen", "Lignes", "Líneas"],
        "status.modified" => ["Modified", "已修改", "已修改", "変更あり", "수정됨", "Geändert", "Modifié", "Modificado"],
        "status.untitled" => ["Untitled", "未命名", "未命名", "無題", "제목 없음", "Unbenannt", "Sans titre", "Sin título"],
        "dialog.unsaved_title" => ["Unsaved Changes", "尚未儲存的變更", "未保存的更改", "未保存の変更", "저장하지 않은 변경 사항", "Ungespeicherte Änderungen", "Modifications non enregistrées", "Cambios sin guardar"],
        "dialog.unsaved_body" => [
            "Save your changes before continuing?", "是否先儲存變更再繼續？", "是否保存更改后再继续？",
            "続行する前に変更を保存しますか？", "계속하기 전에 변경 사항을 저장하시겠습니까?",
            "Änderungen vor dem Fortfahren speichern?", "Enregistrer les modifications avant de continuer ?", "¿Guardar los cambios antes de continuar?"],
        "dialog.discard" => ["Discard", "不儲存", "不保存", "保存しない", "저장 안 함", "Verwerfen", "Ne pas enregistrer", "Descartar"],
        "dialog.cancel" => ["Cancel", "取消", "取消", "キャンセル", "취소", "Abbrechen", "Annuler", "Cancelar"],
        "dialog.close" => ["Close", "關閉", "关闭", "閉じる", "닫기", "Schließen", "Fermer", "Cerrar"],
        "dialog.open_error" => ["Could not open file", "無法開啟檔案", "无法打开文件", "ファイルを開けませんでした", "파일을 열 수 없습니다", "Datei konnte nicht geöffnet werden", "Impossible d’ouvrir le fichier", "No se pudo abrir el archivo"],
        "dialog.export_error" => ["Could not export", "無法匯出", "无法导出", "エクスポートできませんでした", "내보낼 수 없습니다", "Export fehlgeschlagen", "Impossible d’exporter", "No se pudo exportar"],
        "dialog.save_error" => ["Could not save file", "無法儲存檔案", "无法保存文件", "ファイルを保存できませんでした", "파일을 저장할 수 없습니다", "Datei konnte nicht gespeichert werden", "Impossible d’enregistrer le fichier", "No se pudo guardar el archivo"],
        "dialog.backup_error" => ["Could not back up unsaved documents", "無法備份尚未儲存的文件", "无法备份未保存的文档", "未保存の文書をバックアップできませんでした", "저장하지 않은 문서를 백업할 수 없습니다", "Ungespeicherte Dokumente konnten nicht gesichert werden", "Impossible de sauvegarder les documents non enregistrés", "No se pudo crear una copia de los documentos sin guardar"],
        "dialog.recovery_error" => ["Could not restore the previous session", "無法還原上次的工作階段", "无法恢复上次的会话", "前回のセッションを復元できませんでした", "이전 세션을 복원할 수 없습니다", "Die letzte Sitzung konnte nicht wiederhergestellt werden", "Impossible de restaurer la session précédente", "No se pudo restaurar la sesión anterior"],
        "dialog.file_already_open" => ["This file is already open in another tab", "此檔案已在另一個分頁開啟", "此文件已在另一个标签页中打开", "このファイルは別のタブで開いています", "이 파일은 다른 탭에서 이미 열려 있습니다", "Diese Datei ist bereits in einem anderen Tab geöffnet", "Ce fichier est déjà ouvert dans un autre onglet", "Este archivo ya está abierto en otra pestaña"],
        "help.about" => ["About", "關於", "关于", "このアプリについて", "정보", "Über", "À propos", "Acerca de"],
        "help.shortcuts" => ["Keyboard Shortcuts", "鍵盤快捷鍵", "键盘快捷键", "キーボードショートカット", "키보드 단축키", "Tastenkombinationen", "Raccourcis clavier", "Atajos de teclado"],
        "help.about_body" => [
            "A cross-platform Markdown editor written in Rust.\nEdit and preview your documents side by side.",
            "以 Rust 開發的跨平台 Markdown 編輯器。\n並排編輯與預覽，輕鬆撰寫文件。",
            "使用 Rust 开发的跨平台 Markdown 编辑器。\n并排编辑与预览，轻松撰写文档。",
            "Rust 製のクロスプラットフォーム Markdown エディター。\n編集とプレビューを並べて表示できます。",
            "Rust로 만든 크로스 플랫폼 Markdown 편집기입니다.\n문서를 편집하면서 나란히 미리 볼 수 있습니다.",
            "Ein plattformübergreifender Markdown-Editor in Rust.\nDokumente gleichzeitig bearbeiten und in der Vorschau ansehen.",
            "Un éditeur Markdown multiplateforme écrit en Rust.\nRédigez vos documents avec un aperçu côte à côte.",
            "Un editor Markdown multiplataforma escrito en Rust.\nEdita tus documentos junto a su vista previa."],
        _ => return intern_key(key),
    };
    let index = match lang {
        Lang::En => 0,
        Lang::ZhTw => 1,
        Lang::ZhCn => 2,
        Lang::Ja => 3,
        Lang::Ko => 4,
        Lang::De => 5,
        Lang::Fr => 6,
        Lang::Es => 7,
    };
    row[index]
}

fn intern_key(key: &str) -> &'static str {
    use std::{
        collections::HashSet,
        sync::{Mutex, OnceLock},
    };

    static KEYS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut keys = KEYS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&stored) = keys.get(key) {
        return stored;
    }
    let stored: &'static str = Box::leak(key.to_owned().into_boxed_str());
    keys.insert(stored);
    stored
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: &[&str] = &[
        "menu.file",
        "menu.main",
        "menu.edit",
        "menu.view",
        "menu.language",
        "lang.system",
        "menu.theme",
        "menu.font",
        "font.size",
        "font.default",
        "menu.help",
        "file.new",
        "file.close_tab",
        "tab.next",
        "tab.previous",
        "tab.close_others",
        "tab.close_right",
        "tab.close_all",
        "file.open",
        "file.save",
        "file.save_as",
        "file.export",
        "file.quit",
        "edit.undo",
        "edit.redo",
        "edit.cut",
        "edit.copy",
        "edit.paste",
        "edit.select_all",
        "edit.bold",
        "edit.italic",
        "edit.heading",
        "edit.code",
        "edit.link",
        "view.mode_edit",
        "view.mode_preview",
        "view.mode_split",
        "view.mode_hybrid",
        "view.sync_scroll",
        "view.word_wrap",
        "view.line_numbers",
        "view.ruler",
        "view.wrap_auto",
        "ruler.hint",
        "view.zoom_in",
        "view.zoom_out",
        "view.zoom_reset",
        "view.encoding",
        "encoding.reopen",
        "encoding.save",
        "mode.edit",
        "mode.preview",
        "mode.split",
        "mode.hybrid",
        "status.selected",
        "status.chars",
        "status.lines",
        "status.modified",
        "status.untitled",
        "dialog.unsaved_title",
        "dialog.unsaved_body",
        "dialog.save",
        "dialog.discard",
        "dialog.cancel",
        "dialog.close",
        "dialog.open_error",
        "dialog.save_error",
        "dialog.export_error",
        "dialog.backup_error",
        "dialog.recovery_error",
        "dialog.file_already_open",
        "help.about",
        "help.shortcuts",
        "help.about_body",
    ];

    #[test]
    fn every_language_covers_every_key() {
        for &lang in Lang::ALL {
            for &key in KEYS {
                let translated = tr(lang, key);
                assert!(!translated.is_empty(), "{lang:?}: {key}");
                assert_ne!(translated, key, "{lang:?}: {key}");
            }
            assert!(!lang.native_name().is_empty());
        }
    }

    #[test]
    fn language_codes_parse_locales() {
        for (code, expected) in [
            ("en", Lang::En),
            ("zh-TW", Lang::ZhTw),
            ("zh-CN", Lang::ZhCn),
            ("ja", Lang::Ja),
            ("ko", Lang::Ko),
            ("de", Lang::De),
            ("fr", Lang::Fr),
            ("es", Lang::Es),
            ("zh_TW.UTF-8", Lang::ZhTw),
            ("zh-Hant-HK", Lang::ZhTw),
            ("zh_HK", Lang::ZhTw),
            ("zh-MO", Lang::ZhTw),
            ("zh-Hans", Lang::ZhCn),
            ("zh_CN", Lang::ZhCn),
            ("zh-SG", Lang::ZhCn),
            ("zh", Lang::ZhCn),
            ("JA_jp.UTF-8", Lang::Ja),
            ("ko_KR", Lang::Ko),
            ("de_DE@euro", Lang::De),
            ("fr_CA", Lang::Fr),
            ("es_MX", Lang::Es),
            ("en_US", Lang::En),
            ("C.UTF-8", Lang::En),
            ("unknown", Lang::En),
            ("", Lang::En),
        ] {
            assert_eq!(Lang::from_code(code), expected, "{code}");
        }
    }

    #[test]
    fn translations_include_natural_traditional_chinese() {
        assert_eq!(tr(Lang::ZhTw, "file.new"), "新增");
        assert_eq!(tr(Lang::ZhTw, "view.mode_split"), "分割模式");
        assert_eq!(tr(Lang::ZhTw, "view.sync_scroll"), "同步捲動");
        assert_eq!(tr(Lang::ZhTw, "status.chars"), "字元數");
        assert_eq!(tr(Lang::En, "file.new"), "New");
    }

    #[test]
    fn unknown_runtime_keys_remain_valid_after_the_input_is_dropped() {
        let translated = {
            let key = String::from("unknown.runtime.key");
            tr(Lang::Ja, &key)
        };
        assert_eq!(translated, "unknown.runtime.key");
        assert!(std::ptr::eq(translated, tr(Lang::En, translated)));
    }

    #[test]
    fn system_language_is_supported() {
        assert!(Lang::ALL.contains(&Lang::detect_system()));
    }

    #[test]
    fn environment_locale_overrides_system() {
        assert_eq!(
            language_from_environment(|_| Some("en_US.UTF-8".into())),
            Some(Lang::En)
        );
        assert_eq!(
            language_from_environment(|_| Some("ja_JP".into())),
            Some(Lang::Ja)
        );
        assert_eq!(language_from_environment(|_| Some(" ".into())), None);
        assert_eq!(language_from_environment(|_| None), None);
    }
}
