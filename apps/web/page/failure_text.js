// Shown when the app itself can't start, so these can't come from the tables in crates/i18n.
const TEXT = {
  en: ["Fern couldn’t start", "Reload"],
  ru: ["Не удалось запустить Fern", "Перезагрузить"],
  "zh-CN": ["Fern 无法启动", "重新加载"],
  "zh-TW": ["Fern 無法啟動", "重新載入"],
  de: ["Fern konnte nicht gestartet werden", "Neu laden"],
  es: ["No se pudo iniciar Fern", "Recargar"],
  fr: ["Impossible de démarrer Fern", "Recharger"],
  pt: ["Não foi possível iniciar o Fern", "Recarregar"],
  ja: ["Fern を起動できませんでした", "再読み込み"],
  ko: ["Fern을 시작할 수 없습니다", "새로고침"],
  pl: ["Nie udało się uruchomić Fern", "Odśwież"],
  it: ["Impossibile avviare Fern", "Ricarica"],
  tr: ["Fern başlatılamadı", "Yeniden yükle"],
};

export function failureText(languages) {
  for (const tag of languages) {
    const [language, subtag] = tag.toLowerCase().split("-");
    const traditional = ["hant", "tw", "hk", "mo"].includes(subtag);
    const key = language === "zh" ? (traditional ? "zh-TW" : "zh-CN") : language;
    if (TEXT[key]) {
      const [title, reload] = TEXT[key];
      return { title, reload };
    }
  }
  const [title, reload] = TEXT.en;
  return { title, reload };
}
