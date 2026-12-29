"use strict";
const $ = (id) => document.getElementById(id);
const token = location.hash.slice(1);
const colors = [
  "#13796f",
  "#465aba",
  "#b9603b",
  "#7c559d",
  "#307ea0",
  "#8c732f",
  "#b04773",
];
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
    catalog = (await fetchData({})).branches;
    for (const id of ["branch", "other"])
      $(id).replaceChildren(...catalog.map((b) => option(b.name, b.name)));
    $("branch").value = catalog.some((b) => b.name === prev) ? prev : "main";
    branch();
  } catch (e) {
    $("status").textContent = e.message;
  }
}
function reset() {
  focusId = null;
  page = 0;
  load();
}
async function load() {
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
      $("status").textContent = e.message;
    }
  }
}
// Build deterministic undirected layers from the highest-degree hub.
// Keep siblings together so switching revisions doesn't shuffle the canvas.
function arrange(elements) {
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
          x: 205 * (i - (layer.length - 1) / 2),
          y: row * 122,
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
        kind,
        name,
        text: text.length > 46 ? text.slice(0, 44) + "…" : text,
        color: clash
          ? delta["~"]
          : delta[change] ||
            (node
              ? colors[[...labels.keys()].indexOf(kind) % colors.length]
              : "#94a9ac"),
        old: a,
        new: b,
        change,
        clash,
        search: (name + " " + JSON.stringify(n)).toLowerCase(),
      };
      if (!node)
        Object.assign(item, { source: "n" + n.from, target: "n" + n.to });
      elements.push({ group, data: item });
    }
  }
  const nodes = elements.filter((e) => e.group === "nodes").length;
  $("counts").textContent =
    Object.entries(counts)
      .map(([k, v]) => k + v)
      .join("   ") +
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
  cy = cytoscape({
    container: $("cy"),
    elements,
    minZoom: 0.04,
    maxZoom: 2,
    style: [
      {
        selector: "node",
        style: {
          "background-color": "data(color)",
          label: "data(text)",
          width: 154,
          height: 45,
          shape: "round-rectangle",
          "font-size": 13,
          "font-weight": 600,
          "text-max-width": 135,
          "text-wrap": "ellipsis",
          "text-valign": "center",
          color: "#fff",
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
          label: "data(text)",
          "text-rotation": "none",
          "font-size": 12,
          "text-background-color": "#f8faf9",
          "text-background-opacity": 1,
          "text-background-padding": 3,
          color: "#406266",
        },
      },
      {
        selector: ":selected",
        style: {
          "border-width": 4,
          "border-color": "#12343a",
          "line-color": "#12343a",
          "target-arrow-color": "#12343a",
        },
      },
      { selector: ".dim", style: { opacity: 0.12 } },
    ],
    layout: nodes > 90 ? { name: "grid", padding: 44 } : arrange(elements),
  });
  cy.on("tap", "node,edge", (e) => show(e.target));
  cy.on("dbltap", "node", (e) => expand(e.target.data("raw")));
  cy.on("tap", (e) => {
    if (e.target === cy) overview(labels);
  });
  overview(labels);
  filter();
}
function overview(labels) {
  $("type").textContent = "Snapshot";
  $("name").textContent = "Explore connections";
  const d = $("details");
  d.replaceChildren();
  add(
    d,
    "p",
    "Select a node or relationship to see its evidence. Double-click a node to explore its neighbors.",
  );
  const list = $("legend");
  list.replaceChildren();
  add(list, "h3", "Labels");
  let i = 0;
  for (const [label, count] of labels) {
    const button = add(list, "button", "");
    add(button, "i", "").style.setProperty(
      "--color",
      colors[i++ % colors.length],
    );
    add(button, "b", label);
    add(button, "span", count);
    button.onclick = () => {
      $("query").value = label;
      filter();
    };
  }
}
function expand(id) {
  focusId = id;
  page = 0;
  load();
}
function show(ele) {
  const d = ele.data(),
    panel = $("details");
  $("legend").replaceChildren();
  panel.replaceChildren();
  $("type").textContent = d.kind + " · #" + d.raw;
  $("name").textContent = d.name;
  if (d.clash) add(panel, "p", "Conflicting edits: " + d.clash.join(", "));
  if (ele.isNode())
    add(panel, "button", "Load neighbors").onclick = () => expand(d.raw);
  for (const [key, obj] of [
    ["Current", d.new],
    ["Earlier", d.old],
  ]) {
    if (!obj || (key === "Earlier" && d.new && !d.change)) continue;
    add(panel, "h3", key + " · Properties");
    add(panel, "pre", JSON.stringify(obj.facts.properties, null, 2));
    add(panel, "h3", "Evidence");
    add(
      panel,
      "pre",
      obj.facts.evidence.length
        ? JSON.stringify(obj.facts.evidence, null, 2)
        : "No evidence attached",
    );
    add(panel, "h3", "Details");
    add(
      panel,
      "pre",
      JSON.stringify(
        { ...obj, facts: undefined, validity: obj.facts.validity },
        null,
        2,
      ),
    );
  }
}
function filter() {
  if (!cy) return;
  const q = $("query").value.trim().toLowerCase();
  cy.elements().forEach((e) =>
    e.toggleClass("dim", !!q && !e.data("search").includes(q)),
  );
}
$("query").oninput = filter;
$("branch").onchange = branch;
$("history").oninput = reset;
$("compare").onchange = reset;
$("date").onchange = reset;
$("other").onchange = () => {
  comparison();
  reset();
};
$("before").onchange = reset;
$("fit").onclick = () => cy?.fit(undefined, 50);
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
