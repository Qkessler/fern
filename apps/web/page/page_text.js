// Shown while the app itself isn't running, so these can't come from the tables in crates/i18n.
const TEXT = {
  en: ["Fern couldn’t start", "Reload", "Fern is open in another tab", "Close it there and Fern opens here."],
  ru: ["Не удалось запустить Fern", "Перезагрузить", "Fern открыт в другой вкладке", "Закройте её, и Fern откроется здесь."],
  "zh-CN": ["Fern 无法启动", "重新加载", "Fern 已在另一个标签页中打开", "关闭那个标签页后，Fern 会在这里打开。"],
  "zh-TW": ["Fern 無法啟動", "重新載入", "Fern 已在另一個分頁中開啟", "關閉該分頁後，Fern 會在這裡開啟。"],
  de: ["Fern konnte nicht gestartet werden", "Neu laden", "Fern ist in einem anderen Tab geöffnet", "Schließe ihn, dann öffnet sich Fern hier."],
  es: ["No se pudo iniciar Fern", "Recargar", "Fern está abierto en otra pestaña", "Ciérrala y Fern se abrirá aquí."],
  fr: ["Impossible de démarrer Fern", "Recharger", "Fern est ouvert dans un autre onglet", "Fermez-le et Fern s’ouvrira ici."],
  pt: ["Não foi possível iniciar o Fern", "Recarregar", "O Fern está aberto em outra aba", "Feche-a e o Fern abrirá aqui."],
  ja: ["Fern を起動できませんでした", "再読み込み", "Fern は別のタブで開いています", "そのタブを閉じると、ここで開きます。"],
  ko: ["Fern을 시작할 수 없습니다", "새로고침", "Fern이 다른 탭에서 열려 있습니다", "그 탭을 닫으면 여기에서 열립니다."],
  pl: ["Nie udało się uruchomić Fern", "Odśwież", "Fern jest otwarty w innej karcie", "Zamknij ją, a Fern otworzy się tutaj."],
  it: ["Impossibile avviare Fern", "Ricarica", "Fern è aperto in un’altra scheda", "Chiudila e Fern si aprirà qui."],
  tr: ["Fern başlatılamadı", "Yeniden yükle", "Fern başka bir sekmede açık", "O sekmeyi kapatınca Fern burada açılır."],
};

function translation(languages) {
  for (const tag of languages) {
    const [language, subtag] = tag.toLowerCase().split("-");
    const traditional = ["hant", "tw", "hk", "mo"].includes(subtag);
    const key = language === "zh" ? (traditional ? "zh-TW" : "zh-CN") : language;
    if (TEXT[key]) return TEXT[key];
  }
  return TEXT.en;
}

export function pageText(languages) {
  const [failed, reload, openElsewhere, closeOther] = translation(languages);
  return { failed, reload, openElsewhere, closeOther };
}
