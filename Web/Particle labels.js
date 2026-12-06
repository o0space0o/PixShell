export function attachParticleLabels(canvas) {
  const context = canvas.getContext("2d");
  const mask = document.createElement("canvas");
  const maskContext = mask.getContext("2d", {willReadFrequently: true});
  const root = document.documentElement;
  const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
  const forcedColors = matchMedia("(forced-colors: active)");
  const range = document.createRange();
  let ratio = 1;
  let densityProgress = 0;
  let interfaceScale = 1;
  let labels = [];
  let dirty = true;
  let frame;
  let transition;
  let queued;
  const marks = new WeakMap();
  const phaseMilliseconds = 340;
  const maskScale = 3;

  // The actual DOM text supplies layout and accessibility. Rasterize each visual
  // line into a mask so flowing article text and manually sized UI share a renderer.
  function linesFor(text) {
    const lines = [];
    for (let index = 0; index < text.length; index += 1) {
      range.setStart(text, index);
      range.setEnd(text, index + 1);
      const location = range.getBoundingClientRect();
      if (!location.width || !location.height) continue;
      const last = lines[lines.length - 1];
      if (last && last.top === location.top) {
        last.end = index + 1;
        last.right = Math.max(last.right, location.right);
      } else {
        lines.push({start: index, end: index + 1, top: location.top, left: location.left, right: location.right, height: location.height});
      }
    }
    return lines;
  }

  function scrollClip(node) {
    const panel = node.closest(".panel")?.getBoundingClientRect();
    const content = node.closest(".library-scroll")?.getBoundingClientRect();
    if (!panel || !content) return content ?? panel;
    return {
      left: Math.max(panel.left, content.left), right: Math.min(panel.right, content.right),
      top: Math.max(panel.top, content.top), bottom: Math.min(panel.bottom, content.bottom),
    };
  }

  function capture(node) {
    const rect = node.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    const text = node.firstChild;
    if (text?.nodeType !== Node.TEXT_NODE || !text.length) return;
    const style = getComputedStyle(node);
    const clip = scrollClip(node);
    const color = style.color;
    const fontSize = parseFloat(style.fontSize);
    const compactNavigation = root.dataset.interfaceLayout?.includes("compact") && node.closest("#orbit-pages");
    const glyphScale = compactNavigation ? Math.min(interfaceScale, fontSize / 15) : interfaceScale;
    const smallFont = fontSize < 17 * glyphScale;
    // Sample thin strokes more closely at lower device pixel densities.
    const spacing = compactNavigation ? .73 + .07 * densityProgress : .82 + .05 * densityProgress;
    const pitch = (smallFont ? 1.65 : 2) * glyphScale * spacing;
    const rowPitch = pitch * .875;
    const dotFactor = 1.02 - .22 * densityProgress;
    const dotSize = (smallFont ? 1.28 : 1.58) * glyphScale * ratio * dotFactor;
    // Keep readable contrast even while a button is disabled.
    const emphasis = node.matches(":disabled") ? .62 : 1;
    const points = [[], [], [], []];

    for (const line of linesFor(text)) {
      if (clip && (line.top >= clip.bottom || line.top + line.height <= clip.top)) continue;
      const x = line.left - 2;
      const y = line.top - 2;
      mask.width = Math.ceil((line.right - x + 3) * maskScale);
      mask.height = Math.ceil((line.height + 5) * maskScale);
      maskContext.setTransform(maskScale, 0, 0, maskScale, 0, 0);
      maskContext.font = style.fontStyle + " " + style.fontWeight + " " + fontSize + "px " + style.fontFamily;
      if ("letterSpacing" in maskContext) maskContext.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing;
      maskContext.fontKerning = style.fontKerning;
      const content = text.data.slice(line.start, line.end);
      const metrics = maskContext.measureText(content);
      const ascent = Number.isFinite(metrics.fontBoundingBoxAscent) ? metrics.fontBoundingBoxAscent : fontSize * .85;
      const baseline = line.top - y + ascent;
      maskContext.fillText(content, line.left - x, baseline);
      const coverage = maskContext.getImageData(0, 0, mask.width, mask.height).data;
      // Use the Windows particle font's staggered lattice and weighted mask cells.
      const half = .52 * pitch;
      const maxDrift = .14 * pitch;
      for (let row = 0; row * rowPitch < mask.height / maskScale; row += 1) {
        const cy = (row + .5) * rowPitch;
        if (clip && (y + cy < clip.top || y + cy >= clip.bottom)) continue;
        const top = Math.max(0, Math.floor((cy - half) * maskScale));
        const bottom = Math.min(mask.height, Math.ceil((cy + half) * maskScale));
        const centerRow = Math.min(mask.height - 1, Math.floor(cy * maskScale));
        for (let cx = pitch * (row % 2 === 0 ? .4 : .85); cx < mask.width / maskScale; cx += pitch) {
          if (clip && (x + cx < clip.left || x + cx >= clip.right)) continue;
          const left = Math.max(0, Math.floor((cx - half) * maskScale));
          const right = Math.min(mask.width, Math.ceil((cx + half) * maskScale));
          let weight = 0;
          let sampleX = 0;
          let sampleY = 0;
          for (let iy = top; iy < bottom; iy += 1) {
            for (let ix = left; ix < right; ix += 1) {
              const alpha = coverage[(iy * mask.width + ix) * 4 + 3] / 255;
              weight += alpha;
              sampleX += alpha * (ix + .5) / maskScale;
              sampleY += alpha * (iy + .5) / maskScale;
            }
          }
          if (!weight) continue;
          // Keep the stroke center bright and let partial coverage define the edge.
          const centerAlpha = coverage[(centerRow * mask.width + Math.floor(cx * maskScale)) * 4 + 3] / 255;
          const strength = .72 * weight / ((right - left) * (bottom - top)) + .28 * centerAlpha;
          if (strength < .12) continue;
          const dx = Math.max(-maxDrift, Math.min(maxDrift, sampleX / weight - cx));
          const dy = Math.max(-maxDrift, Math.min(maxDrift, sampleY / weight - cy));
          const level = Math.min(3, Math.floor(strength * 5));
          points[level].push((x + cx + dx) * ratio, (y + cy + dy) * ratio);
        }
      }
    }
    return {node, points, color, emphasis, dotSize, glyphScale};
  }

  function sample() {
    ratio = window.devicePixelRatio || 1;
    densityProgress = Math.max(0, Math.min(1, ratio - 1));
    const rect = canvas.getBoundingClientRect();
    const width = Math.round(rect.width * ratio);
    const height = Math.round(rect.height * ratio);
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    labels = Array.from(document.querySelectorAll("[data-particle-text]"), capture).filter(Boolean);
    dirty = false;
  }

  function drawLabel(label, amount, center, target = context) {
    const {points, color, emphasis, dotSize} = label;
    const remaining = 1 - amount;
    const openness = remaining * remaining * (3 - 2 * remaining);
    const fade = Math.sqrt(openness);
    function dotPath(batch, spread) {
      const radius = dotSize * (.16 + .34 * fade) + spread;
      for (let i = 0; i < batch.length; i += 2) {
        let x = batch[i];
        let y = batch[i + 1];
        if (amount) {
          const dx = x - center.x;
          const dy = y - center.y;
          const distance = Math.hypot(dx, dy) / ratio;
          const lane = ((i / 2 * 71) % 29) / 28;
          const twist = (1 - openness) * (.25 + 1.4 * distance / (distance + 145)) * (.65 + .7 * lane);
          const reach = openness * (1 + (lane - .5) * .3 * (1 - openness));
          const sin = Math.sin(twist);
          const cos = Math.cos(twist);
          x = center.x + (dx * cos - dy * sin) * reach;
          y = center.y + (dx * sin + dy * cos) * reach;
        }
        target.moveTo(x + radius, y);
        target.arc(x, y, radius, 0, Math.PI * 2);
      }
    }
    // Occlude the sky only around individual glyph particles, preserving its visibility
    // through the interface while each label keeps contrast over bright formations.
    if (label.shadow !== false) {
      target.globalAlpha = .94 * fade;
      target.fillStyle = "#07070a";
      target.beginPath();
      for (const batch of points) dotPath(batch, ratio * label.glyphScale * (.57 - .12 * densityProgress));
      target.fill();
    }

    target.fillStyle = color;
    const faintDot = .64 - .18 * densityProgress;
    for (let level = 0; level < points.length; level += 1) {
      target.globalAlpha = emphasis * fade * (faintDot + (1 - faintDot) * Math.sqrt(level / 3));
      target.beginPath();
      dotPath(points[level], 0);
      target.fill();
    }
  }

  function groupShape(node, color, size, emphasis = 1) {
    const batch = [];
    const clip = scrollClip(node);
    return {
      label: {node, points: [[], [], [], batch], color, dotSize: size * ratio, emphasis, shadow: false},
      point(x, y) {
        if (clip && (x < clip.left || y < clip.top || x >= clip.right || y >= clip.bottom)) return;
        batch.push(x * ratio, y * ratio);
      },
    };
  }

  function captureMarks(node, rect) {
    const style = getComputedStyle(node, "::before");
    const width = parseFloat(style.width);
    const x = rect.left + (parseFloat(style.left) || 0) + width / 2;
    const y = rect.top + (parseFloat(style.top) || 0) + width / 2;
    const groups = new Map();
    for (const dot of marks.get(node)) {
      const {color, spread, opacity} = dot;
      const key = color + spread + opacity;
      if (!groups.has(key)) {
        const fill = color === "var(--light)" ? style.getPropertyValue("--light").trim() : style.color;
        groups.set(key, groupShape(node, fill, width + 2 * spread, opacity));
      }
      groups.get(key).point(x + dot.x, y + dot.y);
    }
    return Array.from(groups.values(), (group) => group.label);
  }

  function captureRule(node, rect, pseudo) {
    const style = getComputedStyle(node, pseudo);
    const size = parseFloat(style.borderTopWidth);
    if (!size || style.display === "none" || style.borderTopStyle !== "dotted") return;
    const left = rect.left + (parseFloat(style.left) || 0);
    const right = rect.right - (parseFloat(style.right) || 0);
    const top = parseFloat(style.top);
    const y = Number.isFinite(top) ? rect.top + top : rect.bottom - (parseFloat(style.bottom) || 0) - size;
    const group = groupShape(node, style.borderTopColor, size);
    for (let x = left + size / 2; x < right; x += 2 * size) group.point(x, (pseudo ? y : rect.top) + size / 2);
    return group.label;
  }

  function captureIndicator(node, rect) {
    const style = getComputedStyle(node, "::before");
    const size = parseFloat(style.width);
    if (!size || style.content === "none" || style.display === "none") return;
    const group = groupShape(node, style.backgroundColor, size);
    const isState = node.classList.contains("state");
    const x = isState ? rect.left + size / 2 : rect.left + rect.width / 2;
    const y = isState ? rect.top + rect.height / 2 : rect.top + (parseFloat(style.top) || 0) + size / 2;
    group.point(x, y);
    return group.label;
  }

  function snapshot(scopes, includeText = true) {
    if (dirty) sample();
    const dots = includeText ? labels.filter(({node}) => scopes.some((scope) => scope.contains(node))) : [];
    const standaloneRules = ".caption-rule, .tour-timeline span, .capture-progress span";
    const chrome = ".particle-icon, .orbit, .panel, .quiet, .accent, .state, .section-button[aria-expanded=true], " + standaloneRules;
    for (const scope of scopes) {
      const nodes = [...scope.querySelectorAll(chrome)];
      if (scope.matches(chrome)) nodes.unshift(scope);
      for (const node of nodes) {
        const rect = node.getBoundingClientRect();
        if (!rect.width || !rect.height) continue;
        if (marks.has(node)) dots.push(...captureMarks(node, rect));
        else {
          let shape;
          if (node.matches(".state, .section-button")) shape = captureIndicator(node, rect);
          else if (node.matches(".panel")) shape = captureRule(node, rect, "::before");
          else if (node.matches(standaloneRules)) shape = captureRule(node, rect);
          else shape = captureRule(node, rect, "::after");
          if (shape) dots.push(shape);
        }
      }
    }
    return dots;
  }

  function captureOverlay() {
    if (!context || !maskContext || forcedColors.matches) {
      throw new Error("This browser view cannot capture the particle controls. Choose Space only to continue.");
    }
    const rect = canvas.getBoundingClientRect();
    const capture = document.createElement("canvas");
    capture.width = Math.round(rect.width * (window.devicePixelRatio || 1));
    capture.height = Math.round(rect.height * (window.devicePixelRatio || 1));
    const overlay = capture.getContext("2d");
    if (!overlay || !capture.width || !capture.height) throw new Error("The interface could not be captured.");
    const sampleText = dirty && !transition;
    if (!sampleText && canvas.width && canvas.height) overlay.drawImage(canvas, 0, 0, capture.width, capture.height);
    for (const glyph of snapshot([document.querySelector("main")], sampleText)) {
      if (!glyph.node.closest("[data-particle-motion]")) drawLabel(glyph, 0, null, overlay);
    }
    return capture;
  }

  function schedule() {
    if (frame === undefined) frame = requestAnimationFrame(paint);
  }

  function paint(now) {
    frame = undefined;
    const useParticles = context && maskContext && !forcedColors.matches;
    root.classList.toggle("particle-labels", Boolean(useParticles));
    if (transition && !canAnimate()) settle();
    if (!useParticles) return;
    if (ratio !== (window.devicePixelRatio || 1)) {
      if (transition) settle();
      dirty = true;
    }
    if (transition && now - transition.started >= phaseMilliseconds) advance();
    if (dirty) sample();
    context.clearRect(0, 0, canvas.width, canvas.height);
    for (const label of labels) {
      if (transition?.scopes.some((scope) => scope.contains(label.node))) continue;
      drawLabel(label, 0);
    }
    if (transition) {
      const elapsed = Math.min(1, Math.max(0, (now - transition.started) / phaseMilliseconds));
      const amount = transition.phase === "out" ? elapsed : 1 - elapsed;
      for (const label of transition.dots) drawLabel(label, amount, transition.center);
      schedule();
    }
  }

  function canAnimate() {
    return context && maskContext && "inert" in HTMLElement.prototype && !reducedMotion.matches && !forcedColors.matches && !document.hidden;
  }

  function movingScopes(getScopes) {
    return getScopes().filter((node) => node?.getClientRects().length);
  }

  function beginPhase(phase, scopes, request, center) {
    const dots = snapshot(scopes);
    if (!dots.length) return false;
    transition = {phase, scopes, request, center, dots, started: performance.now(), inert: []};
    for (const node of scopes) {
      node.dataset.particleMotion = phase;
      if (phase === "out" && !node.inert) {
        node.inert = true;
        transition.inert.push(node);
      }
    }
    schedule();
    return true;
  }

  function releasePhase() {
    const completed = transition;
    transition = undefined;
    for (const node of completed.scopes) delete node.dataset.particleMotion;
    for (const node of completed.inert) node.inert = false;
    return completed;
  }

  function arrive(request, center) {
    request.update();
    dirty = true;
    const next = movingScopes(request.incoming);
    if (!beginPhase("in", next, request, center ?? request.anchor(ratio))) runQueued();
  }

  function runQueued() {
    if (!queued) return;
    const next = queued;
    queued = undefined;
    exchange(next);
  }

  function advance() {
    const completed = releasePhase();
    if (completed.phase === "in") {
      runQueued();
      return;
    }
    let request = completed.request;
    if (queued) {
      const scopes = movingScopes(queued.outgoing);
      if (scopes.length === completed.scopes.length && scopes.every((node) => completed.scopes.includes(node))) {
        request = queued;
        queued = undefined;
      }
    }
    arrive(request, completed.center);
  }

  function settle() {
    const completed = releasePhase();
    if (completed.phase === "out") completed.request.update();
    if (queued) {
      queued.update();
      queued = undefined;
    }
    invalidate();
  }

  function invalidate() {
    dirty = true;
    schedule();
  }

  function layoutChanged() {
    // A reflow can move the dial and every captured point. Finish the active
    // request before sampling the interface at its new coordinates.
    if (transition) settle();
    invalidate();
  }

  function exchange(request) {
    if (!canAnimate()) {
      if (transition) settle();
      request.update();
      invalidate();
      return;
    }
    if (transition) {
      queued = request;
      return;
    }
    if (dirty) sample();
    const scopes = movingScopes(request.outgoing);
    const center = request.anchor(ratio);
    if (!beginPhase("out", scopes, request, center)) arrive(request);
  }

  new MutationObserver(invalidate).observe(document.querySelector("main"), {
    subtree: true, childList: true, characterData: true, attributes: true,
    attributeFilter: ["hidden", "disabled", "data-active", "data-controls-hidden", "aria-expanded", "aria-pressed"],
  });
  addEventListener("resize", layoutChanged, {passive: true});
  addEventListener("scroll", invalidate, {capture: true, passive: true});
  for (const preference of [forcedColors, reducedMotion]) {
    if (preference.addEventListener) preference.addEventListener("change", invalidate);
    else preference.addListener(invalidate);
  }
  document.addEventListener("visibilitychange", () => {
    if (document.hidden && transition) settle();
  });
  document.fonts?.ready.then(invalidate);
  invalidate();
  return {
    exchange, invalidate, captureOverlay, registerMark: (node, dots) => marks.set(node, dots),
    setInterfaceScale(scale) {
      interfaceScale = scale;
      layoutChanged();
    },
  };
}
