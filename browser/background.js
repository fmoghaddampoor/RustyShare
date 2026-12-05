const HOST = "com.rustyshare.browser";

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: "upload-image", title: "Upload image with RustyShare", contexts: ["image"] });
  chrome.contextMenus.create({ id: "upload-link", title: "Upload link target with RustyShare", contexts: ["link"] });
});

chrome.contextMenus.onClicked.addListener((item) => {
  const url = item.menuItemId === "upload-image" ? item.srcUrl : item.linkUrl;
  if (!url || !/^https?:\/\//.test(url)) {
    chrome.action.setBadgeText({ text: "!" });
    chrome.action.setTitle({ title: "RustyShare accepts HTTP and HTTPS links." });
    return;
  }
  chrome.runtime.sendNativeMessage(HOST, { action: "upload", url }, (reply) => {
    const failure = chrome.runtime.lastError?.message || (!reply?.ok ? reply?.message || "No response from RustyShare" : "");
    chrome.action.setBadgeText({ text: failure ? "!" : "" });
    chrome.action.setTitle({ title: failure || reply.message });
  });
});
