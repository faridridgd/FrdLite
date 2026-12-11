// Sample content script for FrdLite. It only touches pages matched in
// manifest.json (example.com) and uses textContent, never innerHTML.
(function () {
  "use strict";
  if (document.getElementById("frdlite-hello-badge")) return;
  var badge = document.createElement("div");
  badge.id = "frdlite-hello-badge";
  badge.textContent = "Hello from a FrdLite extension";
  badge.style.cssText =
    "position:fixed;right:12px;bottom:12px;z-index:2147483647;" +
    "padding:6px 12px;border-radius:14px;background:#10B981;color:#fff;" +
    "font:13px system-ui,sans-serif;box-shadow:0 2px 8px rgba(0,0,0,.25)";
  document.documentElement.appendChild(badge);
})();
