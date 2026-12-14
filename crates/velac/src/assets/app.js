const editor = document.getElementById("editor");
const gutter = document.getElementById("gutter");
const highlightLayer = document.getElementById("highlight-layer");
const panel = document.getElementById("panel");
const diagnosticsList = document.getElementById("diagnostics");
const diagnosticCount = document.getElementById("diagnostic-count");
const sampleSelect = document.getElementById("sample-select");
const statsEl = document.getElementById("stats");
const cursorStatus = document.getElementById("cursor-status");
const toastEl = document.getElementById("toast");
const analyzeButton = document.getElementById("analyze-button");

const state = {
  source: "",
  data: null,
  stage: "ast",
  renderedStage: null,
  samples: [],
  flatNodes: [],
  activeNode: null,
  dotMode: "ast",
  graphSlots: false,
  requestId: 0,
};

let analyzeTimer = null;
let toastTimer = null;
let panelAnimTimer = null;

init();

async function init() {
  bindEvents();
  try {
    const response = await fetch("/api/samples");
    if (!response.ok) {
      throw new Error(await response.text());
    }
    const payload = await response.json();
    state.samples = payload.samples || [];
    populateSamples();
    const saved = localStorage.getItem("vela-playground-source");
    editor.value = saved !== null ? saved : payload.initial || "";
    syncSampleSelection();
    updateGutter();
    updateCursorStatus();
    renderHighlightLayer();
    await analyze();
  } catch (error) {
    showFatal(error);
  }
}

function bindEvents() {
  analyzeButton.addEventListener("click", () => analyze());

  for (const tab of document.querySelectorAll(".tab")) {
    tab.addEventListener("click", () => {
      state.stage = tab.dataset.stage;
      for (const other of document.querySelectorAll(".tab")) {
        other.classList.toggle("active", other === tab);
      }
      renderStage();
    });
  }

  sampleSelect.addEventListener("change", () => {
    if (sampleSelect.value === "") {
      return;
    }
    const sample = state.samples[Number(sampleSelect.value)];
    if (!sample) {
      return;
    }
    editor.value = sample.source;
    localStorage.setItem("vela-playground-source", sample.source);
    updateGutter();
    updateCursorStatus();
    renderHighlightLayer();
    analyze();
  });

  editor.addEventListener("input", () => {
    syncSampleSelection();
    localStorage.setItem("vela-playground-source", editor.value);
    updateGutter();
    updateCursorStatus();
    renderHighlightLayer();
    scheduleAnalyze();
  });
  editor.addEventListener("scroll", syncEditorScroll);
  editor.addEventListener("click", syncCursorFromEditor);
  editor.addEventListener("keyup", (event) => {
    if (event.key.startsWith("Arrow") || event.key === "Home" || event.key === "End") {
      syncCursorFromEditor();
    } else {
      updateCursorStatus();
    }
  });
  editor.addEventListener("keydown", (event) => {
    if (event.key === "Tab") {
      event.preventDefault();
      insertAtCursor("  ");
    }
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      analyze();
    }
  });
}

function populateSamples() {
  sampleSelect.textContent = "";
  const custom = document.createElement("option");
  custom.value = "";
  custom.textContent = "Custom source";
  sampleSelect.appendChild(custom);
  state.samples.forEach((sample, index) => {
    const option = document.createElement("option");
    option.value = String(index);
    option.textContent = sample.expectsErrors ? `${sample.name} (errors)` : sample.name;
    sampleSelect.appendChild(option);
  });
}

function syncSampleSelection() {
  const index = state.samples.findIndex((sample) => sample.source === editor.value);
  sampleSelect.value = index >= 0 ? String(index) : "";
}

async function analyze() {
  clearTimeout(analyzeTimer);
  const requestId = ++state.requestId;
  const source = editor.value;
  analyzeButton.classList.add("busy");
  try {
    const response = await fetch("/api/analyze", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ source }),
    });
    if (!response.ok) {
      throw new Error(await response.text());
    }
    const data = await response.json();
    if (requestId !== state.requestId) {
      return;
    }
    state.data = data;
    state.source = source;
    renderAll();
  } catch (error) {
    if (requestId !== state.requestId) {
      return;
    }
    showFatal(error);
  } finally {
    if (requestId === state.requestId) {
      analyzeButton.classList.remove("busy");
    }
  }
}

function scheduleAnalyze() {
  clearTimeout(analyzeTimer);
  analyzeTimer = setTimeout(analyze, 240);
}

function updateGutter() {
  const lines = editor.value.split("\n").length;
  const numbers = [];
  for (let line = 1; line <= lines; line += 1) {
    numbers.push(String(line));
  }
  gutter.textContent = numbers.join("\n");
  syncEditorScroll();
}

function syncEditorScroll() {
  gutter.scrollTop = editor.scrollTop;
  highlightLayer.scrollTop = editor.scrollTop;
  highlightLayer.scrollLeft = editor.scrollLeft;
}

function insertAtCursor(text) {
  editor.setRangeText(text, editor.selectionStart, editor.selectionEnd, "end");
  editor.dispatchEvent(new Event("input", { bubbles: true }));
}

function updateCursorStatus() {
  const offset = editor.selectionStart;
  const before = editor.value.slice(0, offset);
  const lines = before.split("\n");
  const line = lines.length;
  const column = lines[lines.length - 1].length + 1;
  cursorStatus.textContent = `${line}:${column}`;
}

function syncCursorFromEditor() {
  updateCursorStatus();
  if (!state.data || (state.stage !== "ast" && state.stage !== "shrub")) {
    return;
  }
  const entry = findNodeAt(editor.selectionStart);
  if (entry) {
    setActiveEntry(entry, false);
  }
}

function renderAll() {
  renderStats(state.data.stats);
  renderDiagnostics();
  renderHighlightLayer();
  renderStage();
}

function renderStats(stats) {
  statsEl.textContent = "";
  const parts = [
    ["tokens", stats.tokens, ""],
    ["groups", stats.topGroups, ""],
    ["items", stats.items, ""],
    ["exprs", stats.exprs, ""],
  ];
  if (stats.errors > 0) {
    parts.push(["errors", stats.errors, "err"]);
  }
  parts.forEach(([label, value, extra], index) => {
    if (index > 0) {
      statsEl.appendChild(textSpan("stat-sep", "·"));
    }
    statsEl.appendChild(textSpan("stat-label", label));
    statsEl.appendChild(textSpan(`stat-value ${extra}`.trim(), String(value)));
  });
  statsEl.classList.toggle("bad", stats.errors > 0);
}

function renderDiagnostics() {
  const diagnostics = state.data.diagnostics;
  diagnosticsList.textContent = "";
  diagnosticCount.textContent = diagnostics.length === 0 ? "ok" : `${diagnostics.length} err`;
  diagnosticCount.className = diagnostics.length === 0 ? "muted good" : "muted bad";
  if (diagnostics.length === 0) {
    const item = document.createElement("li");
    item.className = "diag-empty";
    item.textContent = "no diagnostics";
    diagnosticsList.appendChild(item);
    return;
  }
  for (const diagnostic of diagnostics) {
    const item = document.createElement("li");
    item.className = `diag-item severity-${diagnostic.severity}`;
    const head = document.createElement("div");
    head.className = "diag-head";
    head.appendChild(textSpan("diag-sev", diagnostic.severity));
    head.appendChild(textSpan("diag-loc", `${diagnostic.line}:${diagnostic.column}`));
    head.appendChild(textSpan("diag-msg", diagnostic.message));
    item.appendChild(head);
    if (diagnostic.lineText) {
      item.appendChild(textSpan("diag-line", `${diagnostic.line} | ${diagnostic.lineText}`));
    }
    item.addEventListener("click", () => selectSpan(diagnostic.startUtf16, diagnostic.endUtf16));
    diagnosticsList.appendChild(item);
  }
}

function renderStage() {
  const stageChanged = state.renderedStage !== state.stage;
  state.renderedStage = state.stage;
  panel.textContent = "";
  if (!state.data) {
    panel.appendChild(emptyState("waiting…"));
    return;
  }
  switch (state.stage) {
    case "ast":
      renderTree(state.data.ast);
      break;
    case "shrub":
      renderTree(state.data.shrub);
      break;
    case "tokens":
      renderTokens();
      break;
    case "bindings":
      renderBindings();
      break;
    case "graph":
      renderGraph();
      break;
    case "json":
      renderJson();
      break;
    default:
      renderTree(state.data.ast);
  }
  if (stageChanged) {
    animatePanel();
  }
}

function animatePanel() {
  panel.classList.remove("enter");
  void panel.offsetWidth;
  panel.classList.add("enter");
  clearTimeout(panelAnimTimer);
  panelAnimTimer = setTimeout(() => panel.classList.remove("enter"), 240);
}

function renderTree(root) {
  state.flatNodes = [];
  state.activeNode = null;
  const tree = document.createElement("div");
  tree.className = "tree";
  tree.appendChild(buildNode(root, 0, null));
  panel.appendChild(tree);
}

function buildNode(node, depth, parent) {
  const wrapper = document.createElement("div");
  wrapper.className = "tree-node";
  const row = document.createElement("div");
  row.className = "node-row";

  const children = node.children || [];
  const twisty = document.createElement("span");
  twisty.className = children.length > 0 ? "twisty" : "twisty leaf";
  twisty.textContent = children.length > 0 ? "▸" : "•";

  const kind = document.createElement("span");
  kind.className = `kind ${kindClass(node.kind)}`;
  kind.textContent = node.kind;

  const label = document.createElement("span");
  label.className = "node-label";
  label.textContent = node.label || "";

  const span = document.createElement("span");
  span.className = "node-span";
  if (node.line != null) {
    span.textContent = `${node.line}:${node.column}–${node.endLine}:${node.endColumn}`;
  }

  row.appendChild(twisty);
  row.appendChild(kind);
  row.appendChild(label);
  row.appendChild(span);
  wrapper.appendChild(row);

  const entry = { node, element: wrapper, row, parent, children: [], depth };
  if (parent) {
    parent.children.push(entry);
  }

  let toggle = null;
  if (children.length > 0) {
    const childrenEl = document.createElement("div");
    childrenEl.className = "node-children";
    const inner = document.createElement("div");
    inner.className = "node-children-inner";
    if (depth >= 3) {
      wrapper.classList.add("collapsed");
    }
    for (const child of children) {
      inner.appendChild(buildNode(child, depth + 1, entry));
    }
    childrenEl.appendChild(inner);
    wrapper.appendChild(childrenEl);
    toggle = () => {
      wrapper.classList.toggle("collapsed");
    };
    twisty.addEventListener("click", (event) => {
      event.stopPropagation();
      toggle();
    });
  }

  if (node.startUtf16 != null) {
    state.flatNodes.push(entry);
    row.addEventListener("click", (event) => {
      event.stopPropagation();
      setActiveEntry(entry, true);
      selectSpan(node.startUtf16, node.endUtf16);
    });
  } else if (toggle) {
    row.addEventListener("click", (event) => {
      event.stopPropagation();
      toggle();
    });
  }
  return wrapper;
}

function kindClass(kind) {
  const normalized = String(kind).toLowerCase();
  if (normalized === "slot") {
    return "kind-slot";
  }
  if (
    [
      "call",
      "binary",
      "ident",
      "literal",
      "unary",
      "borrow",
      "assign",
      "field",
      "index",
      "tuple",
      "recordlit",
      "lambda",
    ].includes(normalized)
  ) {
    return "kind-expr";
  }
  if (["block", "if", "match", "return", "arm"].includes(normalized)) {
    return "kind-control";
  }
  if (["type", "params", "typeparams"].includes(normalized)) {
    return "kind-type";
  }
  if (normalized === "pattern") {
    return "kind-pattern";
  }
  if (normalized === "atom") {
    return "kind-atom";
  }
  if (normalized.includes("error")) {
    return "kind-error";
  }
  return "";
}

function setActiveEntry(entry, reveal) {
  if (state.activeNode === entry) {
    return;
  }
  if (state.activeNode) {
    state.activeNode.row.classList.remove("active");
  }
  state.activeNode = entry;
  if (!entry) {
    return;
  }
  entry.row.classList.add("active");
  if (!reveal) {
    return;
  }
  let ancestor = entry.parent;
  while (ancestor) {
    if (ancestor.element.classList.contains("collapsed")) {
      ancestor.element.classList.remove("collapsed");
    }
    ancestor = ancestor.parent;
  }
  entry.row.scrollIntoView({ block: "nearest" });
}

function findNodeAt(offset) {
  let best = null;
  let bestLength = Number.POSITIVE_INFINITY;
  for (const entry of state.flatNodes) {
    const { startUtf16, endUtf16 } = entry.node;
    if (offset < startUtf16 || offset > endUtf16) {
      continue;
    }
    const length = endUtf16 - startUtf16;
    if (length < bestLength || (length === bestLength && entry.depth > (best ? best.depth : -1))) {
      best = entry;
      bestLength = length;
    }
  }
  return best;
}

function selectSpan(start, end) {
  editor.focus();
  const safeStart = clamp(start, 0, editor.value.length);
  const safeEnd = clamp(end, safeStart, editor.value.length);
  editor.setSelectionRange(safeStart, safeEnd);
  const line = editor.value.slice(0, safeStart).split("\n").length;
  const style = window.getComputedStyle(editor);
  const lineHeight = Number.parseFloat(style.lineHeight) || 20;
  const target = Math.max(0, (line - 3) * lineHeight);
  if (target < editor.scrollTop || target > editor.scrollTop + editor.clientHeight - lineHeight * 3) {
    editor.scrollTop = target;
    syncEditorScroll();
  }
  updateCursorStatus();
}

function clamp(value, min, max) {
  return Math.min(Math.max(value, min), max);
}

function renderTokens() {
  if (state.data.tokens.length === 0) {
    panel.appendChild(emptyState("no tokens"));
    return;
  }
  const table = document.createElement("table");
  table.className = "data-table";
  const head = document.createElement("thead");
  const headRow = document.createElement("tr");
  for (const title of ["Kind", "Text", "Line:Col", "Bytes"]) {
    const cell = document.createElement("th");
    cell.textContent = title;
    headRow.appendChild(cell);
  }
  head.appendChild(headRow);
  table.appendChild(head);
  const body = document.createElement("tbody");
  for (const token of state.data.tokens) {
    const row = document.createElement("tr");
    row.appendChild(textCell("cell-kind", token.kind));
    row.appendChild(textCell("cell-text", visibleText(token.text)));
    row.appendChild(textCell("cell-muted", `${token.line}:${token.column}`));
    row.appendChild(textCell("cell-muted", `${token.start}..${token.end}`));
    row.addEventListener("click", () => selectSpan(token.startUtf16, token.endUtf16));
    body.appendChild(row);
  }
  table.appendChild(body);
  panel.appendChild(wrappedTable(table));
}

function wrappedTable(table) {
  const wrap = document.createElement("div");
  wrap.className = "table-wrap";
  wrap.appendChild(table);
  return wrap;
}

function renderBindings() {
  if (state.data.bindings.length === 0) {
    panel.appendChild(emptyState("no bindings"));
    return;
  }
  const table = document.createElement("table");
  table.className = "data-table";
  const head = document.createElement("thead");
  const headRow = document.createElement("tr");
  for (const title of ["#", "Name", "Scopes", "Line:Col"]) {
    const cell = document.createElement("th");
    cell.textContent = title;
    headRow.appendChild(cell);
  }
  head.appendChild(headRow);
  table.appendChild(head);
  const body = document.createElement("tbody");
  for (const binding of state.data.bindings) {
    const row = document.createElement("tr");
    row.appendChild(textCell("cell-muted", `#${binding.id}`));
    row.appendChild(textCell("cell-kind", binding.name));
    row.appendChild(textCell("cell-muted", binding.scopes.map((scope) => `#${scope}`).join(", ")));
    row.appendChild(textCell("cell-muted", `${binding.line}:${binding.column}`));
    row.addEventListener("click", () => selectSpan(binding.startUtf16, binding.endUtf16));
    body.appendChild(row);
  }
  table.appendChild(body);
  panel.appendChild(wrappedTable(table));
}

function renderHighlightLayer() {
  const source = editor.value;
  const highlights =
    state.data && state.data.source === source && Array.isArray(state.data.highlights)
      ? state.data.highlights
      : [];
  highlightLayer.textContent = "";
  const fragment = document.createDocumentFragment();
  let cursor = 0;
  for (const highlight of highlights) {
    const rawStart = clamp(highlight.startUtf16, 0, source.length);
    const rawEnd = clamp(highlight.endUtf16, rawStart, source.length);
    if (rawEnd <= cursor) {
      continue;
    }
    const start = Math.max(rawStart, cursor);
    if (start > cursor) {
      fragment.appendChild(document.createTextNode(source.slice(cursor, start)));
    }
    if (rawEnd > start) {
      fragment.appendChild(textSpan(`hl hl-${highlight.kind}`, source.slice(start, rawEnd)));
    }
    cursor = rawEnd;
  }
  if (cursor < source.length) {
    fragment.appendChild(document.createTextNode(source.slice(cursor)));
  }
  if (source.endsWith("\n")) {
    fragment.appendChild(document.createTextNode(" "));
  }
  highlightLayer.appendChild(fragment);
  syncEditorScroll();
}

const SVG_NS = "http://www.w3.org/2000/svg";
const GRAPH_GAP = 18;
const GRAPH_LEVEL = 64;
const GRAPH_MARGIN = 20;

function renderGraph() {
  const toolbar = document.createElement("div");
  toolbar.className = "code-toolbar";
  const modeSelect = document.createElement("select");
  for (const [value, label] of [["ast", "AST"], ["shrub", "Shrubbery"]]) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = label;
    modeSelect.appendChild(option);
  }
  modeSelect.value = state.dotMode;
  const slotsLabel = document.createElement("label");
  slotsLabel.className = "toggle";
  const slotsInput = document.createElement("input");
  slotsInput.type = "checkbox";
  slotsInput.checked = state.graphSlots;
  slotsLabel.append(slotsInput, document.createTextNode("slots"));
  const zoomOut = toolButton("−", "Zoom out");
  const zoomLabel = textSpan("zoom-label", "100%");
  const zoomIn = toolButton("+", "Zoom in");
  const fit = toolButton("fit", "Fit to width");
  const spacer = document.createElement("span");
  spacer.className = "spacer";
  const copy = document.createElement("button");
  copy.type = "button";
  copy.className = "copy-button";
  copy.textContent = "copy dot";
  toolbar.append(modeSelect, slotsLabel, zoomOut, zoomLabel, zoomIn, fit, spacer, copy);
  panel.appendChild(toolbar);

  const viewport = document.createElement("div");
  viewport.className = "graph-viewport";
  const details = document.createElement("details");
  details.className = "dot-details";
  const summary = document.createElement("summary");
  summary.textContent = "Graphviz DOT export";
  const pre = document.createElement("pre");
  pre.className = "code-view";
  details.append(summary, pre);
  panel.append(viewport, details);

  const view = { svg: null, width: 1, height: 1, zoom: 1 };
  const applyZoom = (zoom) => {
    view.zoom = clamp(zoom, 0.3, 2.5);
    if (view.svg) {
      view.svg.setAttribute("width", String(Math.round(view.width * view.zoom)));
      view.svg.setAttribute("height", String(Math.round(view.height * view.zoom)));
    }
    zoomLabel.textContent = `${Math.round(view.zoom * 100)}%`;
  };
  const fitWidth = () => {
    const available = Math.max(160, viewport.clientWidth - 20);
    applyZoom(clamp(available / Math.max(view.width, 1), 0.3, 1));
  };
  const render = (autoFit) => {
    state.dotMode = modeSelect.value;
    state.graphSlots = slotsInput.checked;
    const root = state.dotMode === "shrub" ? state.data.shrub : state.data.ast;
    pre.textContent = state.dotMode === "shrub" ? state.data.shrubDot : state.data.astDot;
    const model = buildGraphModel(root, state.graphSlots);
    const svg = renderGraphSvg(model, (start, end) => selectSpan(start, end));
    view.svg = svg;
    view.width = model.width;
    view.height = model.height;
    viewport.textContent = "";
    viewport.appendChild(svg);
    if (autoFit) {
      fitWidth();
    } else {
      applyZoom(view.zoom);
    }
  };
  modeSelect.addEventListener("change", () => render(true));
  slotsInput.addEventListener("change", () => render(true));
  zoomOut.addEventListener("click", () => applyZoom(view.zoom / 1.2));
  zoomIn.addEventListener("click", () => applyZoom(view.zoom * 1.2));
  fit.addEventListener("click", fitWidth);
  copy.addEventListener("click", () => copyText(pre.textContent));
  render(true);
}

function toolButton(label, title) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "tool-btn";
  button.textContent = label;
  button.title = title;
  return button;
}

function normalizeGraphNode(node, includeSlots) {
  const children = [];
  for (const child of node.children || []) {
    if (!includeSlots && child.kind === "slot") {
      for (const inner of child.children || []) {
        children.push(normalizeGraphNode(inner, includeSlots));
      }
    } else {
      children.push(normalizeGraphNode(child, includeSlots));
    }
  }
  return { ...node, children };
}

function buildGraphModel(root, includeSlots) {
  const normalized = normalizeGraphNode(root, includeSlots);
  const measure = (node, depth) => {
    const kind = String(node.kind || "node");
    const label = String(node.label || "");
    const width = clamp(Math.max(kind.length, Math.min(label.length, 32)) * 6.4 + 22, 64, 230);
    const height = label ? 38 : 24;
    const children = (node.children || []).map((child) => measure(child, depth + 1));
    const childrenWidth =
      children.reduce((sum, child) => sum + child.subtreeWidth, 0) +
      Math.max(0, children.length - 1) * GRAPH_GAP;
    return {
      node,
      kind,
      label,
      width,
      height,
      depth,
      children,
      subtreeWidth: Math.max(width, childrenWidth),
      x: 0,
      y: 0,
    };
  };
  const tree = measure(normalized, 0);
  const place = (item, left) => {
    item.x = left + item.subtreeWidth / 2;
    item.y = GRAPH_MARGIN + item.height / 2 + item.depth * GRAPH_LEVEL;
    const childrenWidth =
      item.children.reduce((sum, child) => sum + child.subtreeWidth, 0) +
      Math.max(0, item.children.length - 1) * GRAPH_GAP;
    let cursor = left + (item.subtreeWidth - childrenWidth) / 2;
    for (const child of item.children) {
      place(child, cursor);
      cursor += child.subtreeWidth + GRAPH_GAP;
    }
  };
  place(tree, GRAPH_MARGIN);
  let maxX = 0;
  let maxY = 0;
  const visit = (item) => {
    maxX = Math.max(maxX, item.x + item.width / 2);
    maxY = Math.max(maxY, item.y + item.height / 2);
    for (const child of item.children) {
      visit(child);
    }
  };
  visit(tree);
  return {
    root: tree,
    width: Math.ceil(maxX + GRAPH_MARGIN),
    height: Math.ceil(maxY + GRAPH_MARGIN),
  };
}

function svgElement(name, attributes) {
  const element = document.createElementNS(SVG_NS, name);
  for (const [key, value] of Object.entries(attributes)) {
    element.setAttribute(key, String(value));
  }
  return element;
}

function graphColors(kind) {
  switch (kindClass(kind)) {
    case "kind-expr":
      return { fill: "rgba(180, 142, 173, 0.18)", color: "#b48ead" };
    case "kind-control":
      return { fill: "rgba(163, 190, 140, 0.18)", color: "#a3be8c" };
    case "kind-type":
      return { fill: "rgba(129, 161, 193, 0.22)", color: "#81a1c1" };
    case "kind-pattern":
      return { fill: "rgba(235, 203, 139, 0.16)", color: "#ebcb8b" };
    case "kind-atom":
      return { fill: "rgba(208, 135, 112, 0.17)", color: "#d08770" };
    case "kind-error":
      return { fill: "rgba(191, 97, 106, 0.24)", color: "#bf616a" };
    default:
      return { fill: "rgba(136, 192, 208, 0.16)", color: "#88c0d0" };
  }
}

function truncateGraphLabel(text) {
  return text.length > 30 ? `${text.slice(0, 29)}…` : text;
}

function renderGraphSvg(model, onSelect) {
  const svg = svgElement("svg", {
    class: "graph-svg",
    viewBox: `0 0 ${model.width} ${model.height}`,
    width: model.width,
    height: model.height,
    role: "img",
    "aria-label": "AST graph",
  });
  const edges = svgElement("g", {});
  const nodes = svgElement("g", {});
  svg.append(edges, nodes);
  let active = null;

  const drawEdges = (item) => {
    for (const child of item.children) {
      const startY = item.y + item.height / 2;
      const endY = child.y - child.height / 2;
      const midY = (startY + endY) / 2;
      const d = `M ${item.x} ${startY} C ${item.x} ${midY}, ${child.x} ${midY}, ${child.x} ${endY}`;
      edges.appendChild(svgElement("path", { class: "graph-edge", d }));
      drawEdges(child);
    }
  };

  const drawNode = (item) => {
    const colors = graphColors(item.kind);
    const group = svgElement("g", {
      class: "graph-node",
      transform: `translate(${item.x} ${item.y})`,
    });
    group.appendChild(
      svgElement("rect", {
        x: -item.width / 2,
        y: -item.height / 2,
        width: item.width,
        height: item.height,
        rx: 6,
        fill: colors.fill,
      }),
    );
    const kind = svgElement("text", {
      class: "graph-kind",
      x: 0,
      y: item.label ? -4 : 4,
      "text-anchor": "middle",
      fill: colors.color,
    });
    kind.textContent = item.kind;
    group.appendChild(kind);
    if (item.label) {
      const label = svgElement("text", {
        class: "graph-label",
        x: 0,
        y: 10,
        "text-anchor": "middle",
      });
      label.textContent = truncateGraphLabel(item.label);
      group.appendChild(label);
    }
    if (item.node.startUtf16 != null) {
      group.addEventListener("click", (event) => {
        event.stopPropagation();
        if (active) {
          active.classList.remove("active");
        }
        group.classList.add("active");
        active = group;
        onSelect(item.node.startUtf16, item.node.endUtf16);
      });
    }
    const title = svgElement("title", {});
    const span =
      item.node.line != null
        ? ` · ${item.node.line}:${item.node.column}–${item.node.endLine}:${item.node.endColumn}`
        : "";
    title.textContent = `${item.kind} ${item.label}${span}`;
    group.appendChild(title);
    nodes.appendChild(group);
    for (const child of item.children) {
      drawNode(child);
    }
  };

  drawEdges(model.root);
  drawNode(model.root);
  return svg;
}

function renderJson() {
  const toolbar = document.createElement("div");
  toolbar.className = "code-toolbar";
  const copy = document.createElement("button");
  copy.type = "button";
  copy.className = "copy-button";
  copy.textContent = "Copy JSON";
  toolbar.appendChild(copy);
  panel.appendChild(toolbar);
  const pre = document.createElement("pre");
  pre.className = "code-view";
  pre.textContent = JSON.stringify(state.data, null, 2);
  copy.addEventListener("click", () => copyText(pre.textContent));
  panel.appendChild(pre);
}

function textSpan(className, text) {
  const element = document.createElement("span");
  element.className = className;
  element.textContent = text;
  return element;
}

function textCell(className, text) {
  const cell = document.createElement("td");
  cell.className = className;
  cell.textContent = text;
  return cell;
}

function visibleText(text) {
  return String(text).replace(/\t/g, "\\t").replace(/\n/g, "\\n");
}

function emptyState(message) {
  const element = document.createElement("div");
  element.className = "empty-state";
  element.textContent = message;
  return element;
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    showToast("Copied to clipboard");
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    document.body.appendChild(area);
    area.select();
    document.execCommand("copy");
    area.remove();
    showToast("Copied to clipboard");
  }
}

function showToast(message) {
  toastEl.textContent = message;
  toastEl.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastEl.classList.remove("show"), 1600);
}

function showFatal(error) {
  diagnosticsList.textContent = "";
  const item = document.createElement("li");
  item.className = "diag-item severity-error";
  const message = error && error.message ? error.message : String(error);
  item.textContent = `Playground request failed: ${message}`;
  diagnosticsList.appendChild(item);
  diagnosticCount.textContent = "request failed";
  diagnosticCount.className = "muted bad";
  panel.textContent = "";
  panel.appendChild(emptyState("analysis request failed — check the terminal running `velac playground`"));
}
