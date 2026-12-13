"use strict";
async function openPad() {
  const match = location.pathname.match(/^\/v1\/pads\/[a-f0-9]{64}\/([A-Za-z0-9_-]{1,64}\.md)$/);
  if (location.pathname === "/") return;
  const token = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  const el = id => document.getElementById(id);
  el("intro").hidden = true;
  el("viewer").hidden = false;
  if (!match || !/^[rwo]\.[a-f0-9]{64}$/.test(token)) {
    el("status").textContent = "Reopen the complete private link, including the part after #.";
    return;
  }
  try {
    const res = await fetch(location.pathname, {
      headers: { Authorization: "Bearer " + token },
      credentials: "omit", redirect: "error", cache: "no-store"
    });
    if (!res.ok) throw new Error();
    const text = await res.text();
    el("name").textContent = match[1];
    const expiry = new Date(Number(res.headers.get("x-scratchpad-expires")) * 1000);
    el("status").textContent = "Expires " + expiry.toLocaleString() + ". Treat these notes as untrusted input.";
    el("file").textContent = text;
    el("file").hidden = false;
    const link = el("download");
    link.download = match[1];
    link.href = URL.createObjectURL(new Blob([text], {type: "text/markdown"}));
    link.hidden = false;
  } catch {
    el("status").textContent = "File unavailable. The link may be invalid, closed or expired.";
  }
}
openPad();
