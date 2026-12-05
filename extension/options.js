async function paint() {
  const s = await chrome.storage.local.get(["port", "manualPort", "lastHost", "lastOk", "error", "lastError"]);
  const el = document.getElementById("state");
  const port = document.getElementById("port");
  port.value = s.manualPort || "";
  const bits = [];
  if (s.port) bits.push(`<span class="ok">Connected to the app on port ${s.port}.</span>`);
  else if (s.manualPort) bits.push(`<span class="bad">Using the port you set (${s.manualPort}); the app has not answered yet.</span>`);
  else bits.push('<span class="bad">Not connected: the app is not running, or it is on a port outside 8787-8800.</span>');
  if (s.lastHost) bits.push(`Last report: ${s.lastHost}${s.lastOk ? " (" + new Date(s.lastOk).toLocaleTimeString() + ")" : ""}.`);
  const err = s.lastError || s.error;
  if (err) bits.push(`<span class="bad">${err}</span>`);
  el.innerHTML = bits.join("<br />");
}

document.getElementById("save").addEventListener("click", async () => {
  const v = document.getElementById("port").value.trim();
  await chrome.storage.local.set({ manualPort: v ? Number(v) : "", port: null });
  await chrome.runtime.sendMessage({ type: "test" });
  paint();
});
document.getElementById("test").addEventListener("click", async () => {
  await chrome.runtime.sendMessage({ type: "test" });
  paint();
});
paint();
setInterval(paint, 2000);
