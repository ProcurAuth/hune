// The stand-in of the tab Builder in the harness only (web/js/alert/builder.js holds the real tab, 30a.9). It shows the host members that it gets.
export function mountBuilder(panel, host) {
  const p = document.createElement("p");
  p.className = "muted-note";
  p.dataset.testid = "builder-stub";
  p.textContent = `Builder stand-in: host ${host.uid || "new"}, folder ${host.folder || "-"}, ${host.folders.length} folders, ${host.channels.length} channels.`;
  panel.append(p);
  let dirty = false;
  return { destroy() {}, dirty: () => dirty, applyControl() {}, setDirty: (v) => { dirty = v; } };
}
