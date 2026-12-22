"use strict";
// What each of Weft's pages in a chat is made of: what it says to the program that shows it (MCP Apps, 2026-01-26), and
// how it draws. What a tool answered can hold what anybody wrote, a commit's title say, so it is only ever put on the
// page as text, never as markup, and nothing here loads or sends anything anywhere but to that program.
const page = (() => {
  const host = window.parent;
  const waiting = new Map();
  let asked = 0;
  let given = () => {};

  const send = (message) => host.postMessage({ jsonrpc: "2.0", ...message }, "*");

  const ask = (method, params) =>
    new Promise((answered, refused) => {
      asked += 1;
      waiting.set(asked, { answered, refused });
      send({ id: asked, method, params });
    });

  const words = (value, otherwise = "") =>
    typeof value === "string" || typeof value === "number" ? String(value) : otherwise;

  window.addEventListener("message", (event) => {
    const said = event.data;
    if (event.source !== host || typeof said !== "object" || said === null || said.jsonrpc !== "2.0") return;
    if (said.method === undefined) {
      const wanted = waiting.get(said.id);
      if (!wanted) return;
      waiting.delete(said.id);
      if (said.error) wanted.refused(new Error(words(said.error.message, "It did not work.")));
      else wanted.answered(said.result);
    } else if (said.id === undefined) {
      given(said.method, said.params ?? {});
    } else if (said.method === "ping" || said.method === "ui/resource-teardown") {
      send({ id: said.id, result: {} });
    } else {
      send({ id: said.id, error: { code: -32601, message: "method not found" } });
    }
  });

  /** An element holding `parts`: elements as they are, and anything else as text. */
  const element = (name, ...parts) => {
    const made = document.createElement(name);
    made.append(...parts.map((part) => (part instanceof Node ? part : words(part))));
    return made;
  };

  /** One line of a list: what it is, a smaller word on it, and its value. */
  const line = (title, value, note) => {
    const name = element("dt", element("strong", title));
    if (words(note) !== "") name.append(element("small", note));
    return element("div", name, element("dd", value));
  };

  const money = (value) => {
    if (typeof value !== "number" || !Number.isFinite(value)) return "not known";
    return `${value < 0 ? "-" : ""}$${Math.abs(value).toFixed(2)}`;
  };

  /** What a tool's result holds, as the tool answered it; an error with what it says where it was refused. */
  const read = (result) => {
    const parts = Array.isArray(result?.content) ? result.content : [];
    const text = words(parts.find((part) => part?.type === "text")?.text);
    if (result?.isError) throw new Error(text || "It did not work.");
    return JSON.parse(text);
  };

  /** Runs the page: `tool` is what its form calls, and `draw` makes lines of what that tool, or one like it, answered. */
  const start = ({ tool, draw, nothing }) => {
    const out = document.getElementById("out");
    const form = document.querySelector("form");
    const button = document.querySelector("button");

    const say = (kind, text) => {
      out.className = kind;
      out.replaceChildren(text);
    };
    const show = (result) => {
      try {
        const lines = draw(read(result));
        if (lines.length === 0) return say("said", nothing);
        out.className = "";
        out.replaceChildren(element("dl", ...lines));
      } catch (error) {
        say("refused", error instanceof SyntaxError ? "There is nothing here to draw." : error.message);
      }
    };

    given = (method, params) => {
      if (method === "ui/notifications/tool-result") show(params);
      if (method === "ui/notifications/tool-input") {
        for (const [name, value] of Object.entries(params.arguments ?? {})) {
          const field = form.elements.namedItem(name);
          if (field) field.value = words(value);
        }
      }
    };

    const go = async () => {
      if (button.disabled || !form.reportValidity()) return;
      const args = {};
      for (const field of form.elements) {
        if (field.name && field.value !== "") {
          args[field.name] = field.type === "number" ? field.valueAsNumber : field.value.trim();
        }
      }
      button.disabled = true;
      say("said", "Asking Weft…");
      try {
        show(await ask("tools/call", { name: tool, arguments: args }));
      } catch (error) {
        say("refused", error.message);
      }
      button.disabled = false;
    };
    // By its button's own click and the Enter key, as a frame that may not submit a form never hears of one.
    button.addEventListener("click", go);
    form.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.target === button) return;
      event.preventDefault();
      go();
    });

    const tall = () => {
      const { width, height } = document.documentElement.getBoundingClientRect();
      send({ method: "ui/notifications/size-changed", params: { width: Math.ceil(width), height: Math.ceil(height) } });
    };

    const hello = {
      appInfo: { name: "weft", version: "1" },
      appCapabilities: {},
      protocolVersion: "2026-01-26",
    };
    ask("ui/initialize", hello).then(
      (host) => {
        // One that passes on no call of a page's is shown what the tool answered, and no button that would do nothing.
        form.hidden = !host?.hostCapabilities?.serverTools;
        send({ method: "ui/notifications/initialized" });
        new ResizeObserver(tall).observe(document.documentElement);
      },
      () => {},
    );
  };

  return { element, line, money, start, words };
})();
