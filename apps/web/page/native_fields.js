// The browser's own text fields over the text boxes Fern draws, on devices with a touch screen. iOS
// gives its keyboard, edit menu, magnifier and dictation only to a field the finger really touched.
// Fern says after every frame where the fields are. See `desktop_common::text_input::native_field`.

// iOS zooms the page into a field with smaller text. Smaller ones are drawn at this size and scaled.
const SMALLEST_FONT = 16;
// A finger that lands beside the text of a box means the box. Fern still gets every touch, so
// reaching over something else takes nothing from it.
const TOUCH_TARGET = 44;
const SIDE_REACH = 12;
const TAP_SLOP = 10;
const LONGEST_TAP_MS = 400;
const FOCUS_WAIT_MS = 500;
// Real pointer ids are small. With one of those the canvas would capture the finger.
const FORWARDED_POINTER = 1 << 20;
const EDITING_SHORTCUTS = new Set(["a", "c", "v", "x"]);

const canvas = () => document.querySelector("canvas");
const activeField = () => [...fields.values()].find((field) => field.isActive);
const fields = new Map();
let app;
let applying = false;
let touch;

function setStyle(element, values) {
  for (const [name, value] of Object.entries(values)) {
    if (element.style.getPropertyValue(name) !== value) element.style.setProperty(name, value);
  }
}

class Field {
  constructor(id, kind) {
    this.id = id;
    this.kind = kind;
    this.composing = false;
    const element = document.createElement(kind === "multi-line" ? "textarea" : "input");
    this.element = element;
    element.className = "text-field";
    if (kind === "password") {
      element.type = "password";
      element.autocomplete = "current-password";
      element.autocapitalize = "none";
      element.setAttribute("autocorrect", "off");
    } else {
      element.autocomplete = "off";
      element.autocapitalize = "sentences";
      // The browser's grey suggestions would be typed into the text while they are only offered.
      element.setAttribute("writingsuggestions", "false");
    }
    element.spellcheck = kind !== "password";
    element.enterKeyHint = kind === "multi-line" ? "enter" : "done";
    this.listen();
    document.body.append(element);
  }

  listen() {
    const listen = (name, run, options) => this.element.addEventListener(name, run, options);
    listen("focus", () => !applying && app.focused(this.id));
    listen("blur", (event) => this.blurred(event));
    listen("compositionstart", () => { this.composing = true; });
    listen("compositionend", () => {
      this.composing = false;
      this.edited();
    });
    listen("input", () => {
      this.height = undefined;
      this.edited();
    });
    listen("beforeinput", (event) => this.beforeInput(event));
    listen("paste", (event) => {
      const text = event.clipboardData?.getData("text/plain");
      if (text && app.pasted(this.id, text)) event.preventDefault();
    });
    listen("keydown", (event) => this.keyDown(event));
    for (const name of ["pointerdown", "pointermove", "pointerup", "pointercancel"]) {
      listen(name, (event) => this.pointer(event));
    }
    listen("touchend", (event) => this.touchEnd(event), { passive: false });
    listen("wheel", (event) => {
      event.preventDefault();
      canvas().dispatchEvent(new WheelEvent("wheel", event));
    }, { passive: false });
  }

  get isActive() {
    return document.activeElement === this.element;
  }

  blurred(event) {
    // The whole page lost the focus, for example to another app. It comes back to this field.
    if (applying || this.isActive) return;
    // A mouse on the canvas moves the focus to GPUI's hidden field, also when Fern keeps on editing.
    if (event.relatedTarget?.matches("textarea:not(.text-field)")) {
      requestAnimationFrame(() => {
        if (this.wanted && fields.get(this.id) === this) this.focus();
        else app.blurred(this.id);
      });
      return;
    }
    // Going to another field, which reports it.
    if ([...fields.values()].some((field) => field.element === event.relatedTarget)) return;
    app.blurred(this.id);
  }

  edited() {
    if (applying) return;
    const { value, selectionStart, selectionEnd } = this.element;
    const held = [value, selectionStart, selectionEnd, this.composing];
    // The selection's event comes late. By then Fern may have replaced the text, and writes it next.
    if (this.known?.every((part, index) => part === held[index])) return;
    this.known = held;
    app.edited(this.id, ...held);
  }

  beforeInput(event) {
    const shortcut = { historyUndo: "z", historyRedo: "y" }[event.inputType];
    if (!shortcut) return;
    event.preventDefault();
    app.key(this.id, shortcut, true, false, false);
  }

  keyDown(event) {
    // Safari reports the Enter that ends a composition as a key of its own, with this code.
    if (event.isComposing || event.keyCode === 229) return;
    const shortcut = event.metaKey || event.ctrlKey;
    const moves = this.kind !== "multi-line" && (event.key === "ArrowUp" || event.key === "ArrowDown");
    const forApp = ["Enter", "Escape", "Tab"].includes(event.key) || moves
      || (shortcut && event.key.length === 1 && !EDITING_SHORTCUTS.has(event.key.toLowerCase()));
    if (!forApp) return;
    const key = event.key.replace("Arrow", "").toLowerCase();
    const used = app.key(this.id, key, shortcut, event.shiftKey, event.altKey);
    if (used || (event.key === "Enter" && this.kind !== "multi-line")) event.preventDefault();
  }

  /** Lets Fern see the finger too: it scrolls what is under it, and closes menus. */
  pointer(event) {
    if (event.pointerType !== "touch") return;
    if (event.type === "pointerdown" && !touch) {
      touch = { id: event.pointerId, field: this, x: event.clientX, y: event.clientY, start: event.timeStamp, moved: false };
    }
    if (touch?.id !== event.pointerId) return;
    if (event.type === "pointerup") touch.isLifted = true;
    if (Math.hypot(event.clientX - touch.x, event.clientY - touch.y) > TAP_SLOP) touch.moved = true;
    const { pointerType, clientX, clientY, isPrimary, button, buttons } = event;
    canvas().dispatchEvent(new PointerEvent(event.type, {
      pointerId: event.pointerId + FORWARDED_POINTER, pointerType, clientX, clientY, isPrimary, button, buttons, cancelable: true,
    }));
    if (event.type === "pointercancel") endTouch();
  }

  /** Decides whether the browser may treat the finger as a tap on this field. */
  touchEnd(event) {
    // Another finger's end says nothing about the one Fern follows.
    if (!touch?.isLifted) return;
    const ended = touch;
    endTouch();
    if (event.touches.length) return;
    if (ended.moved) {
      if (event.cancelable) event.preventDefault();
      return;
    }
    if (event.timeStamp - ended.start > LONGEST_TAP_MS) return;
    // Fern used the tap for something else, such as ticking a box in the notes.
    if (!this.wanted && !this.isActive) {
      if (event.cancelable) event.preventDefault();
      return;
    }
    if (this.isActive) return;
    if (!this.looksNative) {
      if (event.cancelable) event.preventDefault();
      this.focus();
      return;
    }
    setTimeout(() => {
      if (this.wanted && !this.isActive && fields.get(this.id) === this) this.focus();
    }, FOCUS_WAIT_MS);
  }

  focus() {
    this.element.focus({ preventScroll: true });
  }

  show(place) {
    const { element } = this;
    this.wanted = place.focused;
    this.looksNative = place.looksNative;
    const scale = Math.min(1, place.fontSize / SMALLEST_FONT);
    this.scale = scale;
    if (element.placeholder !== place.placeholder) {
      element.placeholder = place.placeholder;
      element.setAttribute("aria-label", place.placeholder);
    }
    if (element.readOnly !== place.readOnly) element.readOnly = place.readOnly;
    const reach = Math.max(0, (TOUCH_TARGET - place.height) / 2);
    this.reach = reach / scale;
    element.classList.toggle("partly-covered", place.partlyCovered);
    const width = `${(place.width + 2 * SIDE_REACH) / scale}px`;
    const isResized = element.style.width !== width;
    if (isResized) this.height = undefined;
    const isHidden = place.clipTop + place.clipBottom >= place.height;
    const reaches = [reach, SIDE_REACH, reach, SIDE_REACH];
    const clip = [place.clipTop, place.clipRight, place.clipBottom, place.clipLeft]
      .map((side, index) => (side > 0 ? side + reaches[index] : 0));
    setStyle(element, {
      transform: `translate(${place.x - SIDE_REACH}px, ${place.y - reach}px) scale(${scale})`,
      width,
      height: `${(place.height + 2 * reach) / scale}px`,
      padding: `${this.reach}px ${SIDE_REACH / scale}px`,
      "font-family": place.fontFamily,
      "font-size": `${place.fontSize / scale}px`,
      "font-weight": String(place.fontWeight),
      "line-height": `${place.lineHeight / scale}px`,
      "clip-path": isHidden ? "inset(100%)" : clip.some((side) => side > 0) ? `inset(${clip.map((side) => `${side / scale}px`).join(" ")})` : "none",
      "--text": place.text,
      "--placeholder": place.placeholderColor,
      "--caret": place.caret,
    });
    if (place.value !== undefined) this.write(place);
    // The browser scrolls to the caret when it types, not when the field gets narrower.
    if (isResized && this.isActive && element.selectionStart === element.value.length) {
      element.scrollLeft = element.scrollWidth;
    }
  }

  write({ value, selectionStart, selectionEnd }) {
    const { element } = this;
    if (element.value !== value) {
      element.value = value;
      this.height = undefined;
    }
    if (element.selectionStart !== selectionStart || element.selectionEnd !== selectionEnd) {
      element.setSelectionRange(selectionStart, selectionEnd);
    }
    this.known = [value, selectionStart, selectionEnd, this.composing];
  }

  /** How tall the text is by itself, in the page's pixels. */
  textHeight() {
    if (this.kind !== "multi-line") return undefined;
    if (this.height === undefined) {
      const { height } = this.element.style;
      this.element.style.height = "0";
      this.height = this.element.scrollHeight - 2 * this.reach;
      this.element.style.height = height;
    }
    return this.height * this.scale;
  }

  remove() {
    fields.delete(this.id);
    this.element.remove();
  }
}

function endTouch() {
  const { field } = touch;
  touch = undefined;
  if (field.isGone) field.remove();
}

function show(places) {
  applying = true;
  try {
    const gone = new Set(fields.keys());
    for (const place of places) {
      gone.delete(place.id);
      let field = fields.get(place.id);
      if (field && field.kind !== place.kind) {
        field.remove();
        field = undefined;
      }
      if (!field) {
        field = new Field(place.id, place.kind);
        fields.set(place.id, field);
      }
      field.isGone = false;
      field.show(place);
    }
    // Before old fields go: iOS keeps the keyboard open when the next one takes it over.
    const wanted = places.find((place) => place.focused);
    const field = wanted && fields.get(wanted.id);
    if (field && !field.isActive && touch?.field !== field) field.focus();
    if (!wanted) {
      const active = activeField();
      if (active && touch?.field !== active) active.element.blur();
    }
    for (const id of gone) {
      const other = fields.get(id);
      if (touch?.field === other) {
        // The rest of the finger's events go to the element it touched, and Fern waits for them.
        other.isGone = true;
        other.element.blur();
        other.element.style.setProperty("clip-path", "inset(100%)");
      } else {
        other.remove();
      }
    }
    const active = activeField();
    return active && { id: active.id, height: active.textHeight() };
  } finally {
    applying = false;
  }
}

document.addEventListener("selectionchange", () => {
  if (!applying) activeField()?.edited();
});

// GPUI hears keys through a hidden field of its own, which loses them once a real field was used.
for (const name of ["keydown", "keyup"]) {
  document.addEventListener(name, (event) => {
    if (event.target !== document.body || !app) return;
    const forwarded = new KeyboardEvent(name, event);
    document.querySelector("textarea:not(.text-field)")?.dispatchEvent(forwarded);
    if (forwarded.defaultPrevented) event.preventDefault();
  });
}

function write(id, value, selectionStart, selectionEnd) {
  applying = true;
  fields.get(id)?.write({ value, selectionStart, selectionEnd });
  applying = false;
}

/** Starts with the callbacks in `handlers` and returns what Fern calls after a frame or a key. */
export function start(handlers, fonts) {
  app = handlers;
  for (const { family, weight, data } of fonts) {
    const face = new FontFace(family, data, { weight: String(weight) });
    document.fonts.add(face);
    face.load().catch(console.warn);
  }
  return { show, write };
}
