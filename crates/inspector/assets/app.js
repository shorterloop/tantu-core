"use strict";
const $ = (id) => document.getElementById(id);
const token = location.hash.slice(1);
const colors = [
  "#416be0",
  "#119c94",
  "#9161d4",
  "#d8722d",
  "#c94c87",
  "#53738a",
  "#787a3c",
];
const icons = {
  database:
    "M4 5a8 3 0 1 0 16 0a8 3 0 1 0-16 0M4 5v14a8 3 0 0 0 16 0V5M4 12a8 3 0 0 0 16 0",
  branch:
    "M6 4v13m0 0c0-7 12-2 12-11M3 19a3 3 0 1 0 6 0a3 3 0 1 0-6 0M15 4a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
  refresh: "M20 5v6h-6M4 19v-6h6M20 11A8 8 0 0 0 5 8M4 13a8 8 0 0 0 15 3",
  path: "M6 5h10a3.5 3.5 0 0 1 0 7H8a3.5 3.5 0 0 0 0 7h10M2 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M18 19a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
  search: "M3 10a7 7 0 1 0 14 0a7 7 0 1 0-14 0M15 15l6 6",
  fit: "M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5",
  Service: "M12 2l9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10",
  Client: "M3 4h18v13H3zM12 17v4M8 21h8",
  External:
    "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0M4 12h16M12 4q-7 8 0 16q7-8 0-16",
  Queue: "M3 6h18M3 12h18M3 18h18M7 4v4m9 2v4m-6 2v4",
  Person: "M8 7a4 4 0 1 0 8 0a4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0",
};
icons.Database = icons.database;
const ns = "http://www.w3.org/2000/svg";
for (const el of document.querySelectorAll("[data-icon]")) {
  const svg = document.createElementNS(ns, "svg"),
    path = document.createElementNS(ns, "path");
  for (const [k, v] of Object.entries({
    width: 16,
    height: 16,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "stroke-width": 1.8,
    "aria-hidden": true,
  }))
    svg.setAttribute(k, v);
  path.setAttribute("d", icons[el.dataset.icon]);
  svg.append(path);
  el.prepend(svg);
}
function glyph(kind) {
  const d = Object.hasOwn(icons, kind) ? icons[kind] : icons.Service;
  return (
    "data:image/svg+xml;charset=utf-8," +
    encodeURIComponent(
      '<svg xmlns="' +
        ns +
        '" viewBox="0 0 24 24" width="25" height="25"><path d="' +
        d +
        '" stroke="white" fill="none" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/></svg>',
    )
  );
}
let sample = false,
  selected = null,
  tab = "nodes",
  catalogSeq = 0;
const sampleXY = {
  1: [0, 0],
  2: [-190, -130],
  3: [-190, 130],
  4: [0, -245],
  5: [190, -130],
  6: [190, 130],
  7: [0, 245],
  8: [-370, 0],
  9: [370, 0],
  10: [370, -245],
  11: [370, 245],
  12: [190, -305],
};
const delta = { "+": "#098359", "−": "#c84646", "~": "#bb770a" };
let catalog = [],
  focusId = null,
  page = 0,
  request = 0,
  cy;
const historyOf = (name) => catalog.find((b) => b.name === name).history;
const option = (text, value) => new Option(text, value);
const labelOf = (n) => n.labels?.[0] || "Node";
function title(n, id) {
  const p = n.facts.properties;
  return n.kind || p.name?.Text || p.title?.Text || labelOf(n) + " " + id;
}
function add(parent, tag, text) {
  const e = document.createElement(tag);
  e.textContent = text;
  parent.append(e);
  return e;
}
async function fetchData(args) {
  const res = await fetch("/data?" + new URLSearchParams(args), {
    headers: { "X-Tantu": token },
  });
  if (!res.ok)
    throw Error(
      "View unavailable. Check your session link or refresh branches.",
    );
  return JSON.parse(await res.text(), (_, v, ctx) =>
    typeof v === "number" && !Number.isSafeInteger(v) && ctx?.source
      ? ctx.source
      : v,
  );
}
function comparison() {
  const revs = historyOf($("other").value);
  $("before").replaceChildren(...revs.map((r) => option("#" + r, r)));
  $("before").value =
    revs[
      Math.max(
        0,
        revs.length - ($("branch").value === $("other").value ? 2 : 1),
      )
    ];
}
function branch() {
  const h = historyOf($("branch").value);
  $("history").max = h.length - 1;
  $("history").value = h.length - 1;
  $("other").value = "main";
  comparison();
  reset();
}
async function refresh() {
  try {
    const prev = $("branch").value;
    const seq = ++catalogSeq;
    const response = await fetchData({});
    if (seq !== catalogSeq) return;
    catalog = response.branches;
    sample = response.sample;
    $("file").textContent = response.file;
    $("sample").hidden = !sample;
    document.title = response.file + " · Tantu Explorer";
    for (const id of ["branch", "other"])
      $(id).replaceChildren(...catalog.map((b) => option(b.name, b.name)));
    $("branch").value = catalog.some((b) => b.name === prev) ? prev : "main";
    branch();
  } catch (e) {
    $("status").textContent = e.message;
  }
}
function reset() {
  $("changed").checked = false;
  $("query").value = "";
  focusId = null;
  page = 0;
  load();
}
async function load() {
  if (!catalog.length) return;
  closePath();
  const seq = ++request;
  const branch = $("branch").value,
    revision = historyOf(branch)[$("history").value];
  $("revision").textContent = "#" + revision;
  $("comparebar").hidden = !$("compare").checked;
  const params = { branch, revision, page };
  if (focusId !== null) params.focus = focusId;
  if ($("compare").checked)
    Object.assign(params, {
      compare: $("other").value,
      before: $("before").value,
    });
  if ($("date").value) params.at = Date.parse($("date").value) * 1000;
  $("status").textContent = "Reading snapshot…";
  try {
    const data = await fetchData(params);
    if (seq === request) render(data);
  } catch (e) {
    if (seq === request) {
      cy?.destroy();
      cy = null;
      $("list").replaceChildren();
      $("details").replaceChildren();
      $("name").textContent = "Snapshot unavailable";
      $("type").textContent = "";
      $("status").textContent = e.message;
    }
  }
}
// Build deterministic undirected layers from the highest-degree hub.
// Keep siblings together so switching revisions doesn't shuffle the canvas.
function arrange(elements) {
  if (
    sample &&
    elements
      .filter((e) => e.group === "nodes")
      .every((e) => sampleXY[e.data.raw])
  )
    return {
      name: "preset",
      positions: (n) => {
        const [x, y] = sampleXY[n.data("raw")];
        return { x, y };
      },
    };
  const links = new Map(
    elements
      .filter((e) => e.group === "nodes")
      .map((e) => [e.data.id, new Set()]),
  );
  for (const {
    data: { source, target },
  } of elements.filter((e) => e.group === "edges")) {
    links.get(source).add(target);
    links.get(target).add(source);
  }
  const unplaced = new Set(
    [...links.keys()].sort((a, b) => links.get(b).size - links.get(a).size),
  );
  const positions = new Map();
  let row = 0;
  while (unplaced.size) {
    let layer = [[...unplaced][0]];
    unplaced.delete(layer[0]);
    while (layer.length) {
      const next = [];
      layer.forEach((id, i) => {
        positions.set(id, {
          x: 175 * (i - (layer.length - 1) / 2),
          y: row * 150,
        });
        for (const child of links.get(id))
          if (unplaced.delete(child)) next.push(child);
      });
      row++;
      layer = next;
    }
  }
  if (row > 10 || Math.max(...Array.from(links.values(), (s) => s.size)) > 10)
    return { name: "grid", padding: 40 };
  return {
    name: "preset",
    positions: (n) => positions.get(n.id()),
    padding: 40,
  };
}
function render({ current, before, total, size, conflicts }) {
  cy?.destroy();
  const elements = [],
    labels = new Map(),
    counts = { "+": 0, "−": 0, "~": 0 };
  for (const group of ["nodes", "edges"]) {
    const earlier = before?.[group] || {},
      now = current[group];
    for (const id of new Set([...Object.keys(now), ...Object.keys(earlier)])) {
      const a = earlier[id],
        b = now[id],
        n = b || a;
      const change = !before
        ? ""
        : !a
          ? "+"
          : !b
            ? "−"
            : JSON.stringify(a) !== JSON.stringify(b)
              ? "~"
              : "";
      if (change) counts[change]++;
      const node = group === "nodes",
        kind = node ? labelOf(n) : n.kind;
      if (node) labels.set(kind, (labels.get(kind) || 0) + 1);
      const clash = conflicts[(node ? "n" : "e") + id];
      const name = title(n, id),
        text = (clash ? "! " : change ? change + " " : "") + name;
      const item = {
        id: (node ? "n" : "e") + id,
        raw: id,
        glyph: node ? glyph(kind) : "",
        kind,
        name,
        text: text.length > 19 ? text.slice(0, 18) + "…" : text,
        color: clash
          ? delta["~"]
          : delta[change] ||
            (node
              ? colors[[...labels.keys()].indexOf(kind) % colors.length]
              : "#91a4bd"),
        old: a,
        new: b,
        change,
        clash,
        search: (id + " " + name + " " + JSON.stringify([a, b])).toLowerCase(),
      };
      if (!node)
        Object.assign(item, { source: "n" + n.from, target: "n" + n.to });
      elements.push({ group, data: item });
    }
  }
  const nodes = elements.filter((e) => e.group === "nodes").length;
  $("counts").textContent =
    Object.entries(counts)
      .map(
        ([k, v]) =>
          v + " " + { "+": "added", "−": "removed", "~": "modified" }[k],
      )
      .join(" · ") +
    " · " +
    Object.keys(conflicts).length +
    " field conflicts";
  $("status").textContent =
    nodes +
    " nodes · " +
    (elements.length - nodes) +
    (elements.length - nodes === 1 ? " edge" : " edges") +
    " in view" +
    (total > size ? " · Showing part of the graph" : "") +
    (current.truncated || before?.truncated ? " · Edge limit reached" : "");
  $("page").textContent =
    page + 1 + " / " + Math.max(1, Math.ceil(total / size));
  $("prev").disabled = page === 0;
  $("next").disabled = (page + 1) * size >= total;
  $("reset").hidden = focusId === null;
  $("empty").hidden = nodes !== 0;
  $("nodes").textContent = "Nodes " + nodes;
  $("edges").textContent = "Edges " + (elements.length - nodes);
  cy = cytoscape({
    container: $("cy"),
    elements,
    selectionType: "single",
    minZoom: 0.02,
    maxZoom: 3,
    layout: { name: "preset", fit: false },
    style: [
      {
        selector: "node",
        style: {
          width: 52,
          height: 52,
          "background-color": "data(color)",
          "border-color": "#fff",
          "border-width": 3,
          "background-image": "data(glyph)",
          "background-width": 26,
          "background-height": 26,
          label: "data(text)",
          color: "#162744",
          "font-family": "Segoe UI, system-ui, sans-serif",
          "font-size": 15,
          "font-weight": 650,
          "text-margin-y": -6,
          "text-outline-color": "#f8fafc",
          "text-outline-width": 3,
        },
      },
      {
        selector: "edge",
        style: {
          "curve-style": "bezier",
          "target-arrow-shape": "triangle",
          "target-arrow-color": "data(color)",
          "line-color": "data(color)",
          width: 1.9,
          "arrow-scale": 1.1,
          label: "data(text)",
          "font-family": "Segoe UI, system-ui, sans-serif",
          "font-size": 13,
          "text-background-color": "#f8fafc",
          "text-background-opacity": 1,
          "text-background-padding": 4,
          color: "#52657f",
        },
      },
      { selector: "edge.quiet", style: { label: "" } },
      {
        selector: "node.picked",
        style: {
          "border-color": "#fff",
          "underlay-color": "data(color)",
          "underlay-opacity": 0.22,
          "underlay-padding": 7,
          "underlay-shape": "ellipse",
          "font-weight": 800,
        },
      },
      {
        selector: "edge.picked,edge.trace",
        style: {
          width: 3.5,
          "line-color": "#205cd4",
          "target-arrow-color": "#205cd4",
          color: "#1749b8",
          "font-weight": 700,
        },
      },
      {
        selector: "node.trace",
        style: { "border-color": "#132f66", "border-width": 4 },
      },
      { selector: ".dim", style: { opacity: 0.12 } },
    ],
  });
  cy.on("tap", "node,edge", (e) => choose(e.target));
  cy.on("dbltap", "node", (e) => expand(e.target.data("raw")));
  cy.on("tap", (e) => {
    if (e.target === cy) choose(null);
  });
  cy.edges().toggleClass("quiet", !$("labels").checked);
  relayout(elements);
  const items = cy
    .nodes()
    .filter((n) => !!n.data("new"))
    .sort((a, b) => a.data("name").localeCompare(b.data("name")));
  for (const key of ["from", "to"])
    $(key).replaceChildren(
      ...items.map((n) =>
        option(n.data("name") + " · " + n.data("raw"), n.id()),
      ),
    );
  $("paths").disabled = !items.length;
  if (items.length > 1) $("to").selectedIndex = 1;
  if (sample && cy.hasElementWithId("n10")) $("to").value = "n10";
  const initial = focusId ? "n" + focusId : selected || (sample ? "n1" : "");
  setTab(tab);
  choose(
    initial && cy.hasElementWithId(initial) ? cy.getElementById(initial) : null,
  );
}
function fit() {
  if (!cy?.nodes().length) return;
  cy.resize();
  cy.fit(cy.elements(), Math.min(68, cy.width() * 0.12));
  if (cy.zoom() > 1.4) {
    cy.zoom(1.4);
    cy.center();
  }
}
function relayout(elements) {
  if (!cy?.nodes().length) return;
  const name = $("layout").value;
  const config =
    name === "auto"
      ? cy.nodes().length > 90
        ? { name: "grid" }
        : arrange(
            elements ||
              cy.elements().map((e) => ({ group: e.group(), data: e.data() })),
          )
      : { name };
  cy.layout({ ...config, fit: false, animate: false }).run();
  fit();
}
function dot(el, color) {
  const marker = add(el, "i", "");
  marker.className = "dot";
  marker.style.setProperty("--color", color);
}
function setTab(group) {
  tab = group;
  for (const id of ["nodes", "edges"])
    $(id).setAttribute("aria-pressed", id === tab);
  const kinds = [...new Set(cy[tab]().map((e) => e.data("kind")))].sort();
  $("kind").replaceChildren(
    option("All " + (group === "nodes" ? "labels" : "relationships"), ""),
    ...kinds.map((k) => option(k, k)),
  );
  filter();
}
function filter() {
  if (!cy) return;
  const q = $("query").value.trim().toLowerCase(),
    kind = $("kind").value;
  const changes = $("compare").checked && $("changed").checked;
  const matches = (e) =>
    (!q || e.data("search").includes(q)) &&
    (!changes || e.data("change") || e.data("clash"));
  const records = cy[tab]().filter(
    (e) => matches(e) && (!kind || e.data("kind") === kind),
  );
  const list = $("list");
  list.replaceChildren();
  if (!records.length) add(list, "p", "No matching " + tab + " on this page.");
  for (const e of records) {
    const d = e.data(),
      button = add(list, "button", "");
    button.className = "record";
    button.dataset.id = d.id;
    button.setAttribute("aria-pressed", selected === d.id);
    dot(button, d.color);
    const name = add(button, "span", d.name);
    add(
      name,
      "small",
      e.isNode()
        ? d.kind
        : e.source().data("name") + " → " + e.target().data("name"),
    );
    if (d.change || d.clash) add(button, "em", d.clash ? "!" : d.change);
    button.onclick = () => choose(e, true);
  }
  if (!$("finder").hidden) return;
  cy.batch(() => {
    cy.elements().removeClass("dim");
    if (q || kind || changes) {
      const visible = kind ? records : cy.elements().filter(matches);
      cy.elements()
        .difference(visible.union(visible.edges().connectedNodes()))
        .addClass("dim");
    }
  });
}
function expand(id) {
  focusId = id;
  page = 0;
  selected = "n" + id;
  $("query").value = "";
  load();
}
function row(parent, key, value) {
  add(parent, "dt", key);
  add(parent, "dd", String(value));
}
function connect(panel, el, name, subtext, arrow) {
  const b = add(panel, "button", "");
  b.className = "connection";
  add(b, "span", arrow);
  add(add(b, "span", name), "small", subtext);
  b.onclick = () => choose(el, true);
}
function choose(ele, center = false) {
  if (!cy) return;
  const panel = $("details");
  panel.replaceChildren();
  $("type").replaceChildren();
  selected = ele ? ele.id() : null;
  $("clear").hidden = !ele;
  cy.elements().removeClass("picked");
  for (const button of $("list").children)
    if (button.dataset.id)
      button.setAttribute("aria-pressed", button.dataset.id === selected);
  if (!ele) {
    $("type").textContent = "Overview";
    $("name").textContent = "Explore connections";
    add(
      panel,
      "p",
      "Select a node or edge to inspect it. Double-click a node to open its neighborhood.",
    );
    const kinds = new Map();
    cy.nodes().forEach((n) => {
      const k = n.data("kind");
      if (!kinds.has(k)) kinds.set(k, { color: n.data("color"), count: 0 });
      kinds.get(k).count++;
    });
    add(panel, "h3", "Node labels");
    for (const [kind, { color, count }] of kinds) {
      const b = add(panel, "button", "");
      b.className = "legend";
      dot(b, color);
      add(b, "b", kind);
      add(b, "span", count);
      b.onclick = () => {
        setTab("nodes");
        $("kind").value = kind;
        filter();
      };
    }
    return;
  }
  const d = ele.data();
  ele.addClass("picked").removeClass("dim");
  if (center) {
    if (cy.zoom() < 0.6) cy.zoom(1);
    const p = ele.renderedPosition();
    if (
      ele.isEdge() ||
      p.x < 45 ||
      p.y < 65 ||
      p.x > cy.width() - 45 ||
      p.y > cy.height() - 90
    )
      cy.center(ele);
  }
  dot($("type"), d.color);
  add(
    $("type"),
    "span",
    d.kind +
      (d.change
        ? " · " + { "+": "Added", "−": "Removed", "~": "Modified" }[d.change]
        : ""),
  );
  $("name").textContent = d.name;
  if (d.clash) add(panel, "p", "Conflicting fields: " + d.clash.join(", "));
  if (ele.isNode()) {
    const b = add(panel, "button", "Explore neighbors");
    b.className = "primary";
    b.onclick = () => expand(d.raw);
  } else {
    connect(panel, ele.source(), ele.source().data("name"), "Source", "←");
    connect(panel, ele.target(), ele.target().data("name"), "Target", "→");
  }
  for (const [key, obj] of [
    ["Current", d.new],
    ["Comparison", d.old],
  ]) {
    if (!obj || (key === "Comparison" && d.new && !d.change)) continue;
    add(panel, "h3", d.change ? key + " properties" : "Properties");
    const dl = add(panel, "dl", "");
    for (const [k, v] of Object.entries(obj.facts.properties)) {
      const [type, value] = Object.entries(v)[0];
      row(dl, k, type === "Bytes" ? value.length + " bytes" : value);
    }
    if (!dl.children.length) add(panel, "p", "No properties");
    const evidence = obj.facts.evidence;
    const source = add(panel, "details", "");
    add(source, "summary", "Evidence (" + evidence.length + ")");
    if (!evidence.length) add(source, "p", "No evidence attached");
    else add(source, "pre", JSON.stringify(evidence, null, 2));
    const raw = add(panel, "details", "");
    add(raw, "summary", "Record data");
    add(raw, "pre", JSON.stringify({ id: d.raw, ...obj }, null, 2));
  }
  if (ele.isNode()) {
    const links = ele.connectedEdges();
    add(panel, "h3", "Connections (" + links.length + ")");
    for (const edge of links) {
      const out = edge.source().id() === selected;
      const neighbor = out ? edge.target() : edge.source();
      connect(
        panel,
        neighbor,
        neighbor.data("name"),
        edge.data("text"),
        out ? "→" : "←",
      );
    }
  }
  $("details").parentElement.scrollTop = 0;
}
function closePath() {
  $("finder").hidden = true;
  $("paths").setAttribute("aria-expanded", false);
  cy?.elements().removeClass("trace dim");
}
$("paths").onclick = () => {
  if (!cy) return;
  if (!$("finder").hidden) {
    closePath();
    filter();
    return;
  }
  $("paths").setAttribute("aria-expanded", true);
  $("finder").hidden = false;
  if (selected?.startsWith("n") && cy.getElementById(selected).data("new"))
    $("from").value = selected;
  $("route").textContent =
    "Directed paths on this page of the current revision.";
  cy.elements().removeClass("dim");
};
$("finder").onsubmit = (e) => {
  e.preventDefault();
  const start = $("from").value,
    end = $("to").value;
  const queue = [start],
    seen = new Map([[start, null]]);
  for (let i = 0; i < queue.length && !seen.has(end); i++) {
    const current = cy.getElementById(queue[i]);
    for (const edge of current.outgoers("edge")) {
      const next = edge.target().id();
      if (!edge.data("new") || seen.has(next)) continue;
      seen.set(next, edge);
      queue.push(next);
    }
  }
  cy.elements().removeClass("dim trace");
  if (!seen.has(end)) {
    $("route").textContent =
      "No directed path on this page of the current revision.";
    return;
  }
  const chain = [cy.getElementById(end)];
  while (seen.get(chain[0].id())) {
    const edge = seen.get(chain[0].id());
    chain.unshift(edge.source(), edge);
  }
  cy.elements().addClass("dim");
  for (const el of chain) el.removeClass("dim").addClass("trace");
  const count = (chain.length - 1) / 2;
  $("route").textContent =
    count +
    " hop" +
    (count === 1 ? "" : "s") +
    " · " +
    chain
      .filter((el) => el.isNode())
      .map((el) => el.data("name"))
      .join(" → ");
};
for (const id of ["nodes", "edges"])
  $(id).onclick = () => {
    if (cy) {
      closePath();
      setTab(id);
    }
  };
for (const id of ["kind", "changed", "query"])
  $(id).oninput = () => {
    closePath();
    filter();
  };
$("labels").onchange = () =>
  cy?.edges().toggleClass("quiet", !$("labels").checked);
$("clear").onclick = () => choose(null);
$("layout").onchange = () => relayout();
$("fit").onclick = fit;
for (const id of ["in", "out"])
  $(id).onclick = () => {
    if (cy)
      cy.zoom({
        level: cy.zoom() * (id === "in" ? 1.25 : 0.8),
        renderedPosition: { x: cy.width() / 2, y: cy.height() / 2 },
      });
  };
window.addEventListener("resize", fit);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    closePath();
    filter();
  }
  if (e.key === "/" && !["INPUT", "SELECT"].includes(e.target.tagName)) {
    e.preventDefault();
    $("query").focus();
  }
});

$("branch").onchange = branch;
$("history").oninput = reset;
$("compare").onchange = reset;
$("date").onchange = reset;
$("other").onchange = () => {
  comparison();
  reset();
};
$("before").onchange = reset;

$("reset").onclick = reset;
$("prev").onclick = () => {
  page--;
  load();
};
$("next").onclick = () => {
  page++;
  load();
};
$("refresh").onclick = refresh;
refresh();
