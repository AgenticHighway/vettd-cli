// Runs the dashboard page's own script against a stub page, for the tests of
// what it shows. There is no real browser in them.
import vm from "node:vm";

/** Run the page's script. `edit` changes the export first; `show(page,
 * range)` returns a page's text, and `html` its last markup. */
export function open(html, edit = (x) => x) {
  const [, json] = html.match(/<script id="lens-export"[^>]*>(.*?)<\/script>/s);
  const script = html.slice(html.lastIndexOf("<script>") + 8, html.lastIndexOf("</script>"));
  const nodes = {};
  const node = (id) => (nodes[id] ??= { textContent: "null", innerHTML: "", setAttribute() {} });
  node("lens-export").textContent = JSON.stringify(edit(JSON.parse(json)));
  node("lens-left").textContent = html.match(/<script id="lens-left"[^>]*>(.*?)<\/script>/s)[1];
  const location = { hash: "" };
  const context = vm.createContext({
    // Charts are drawn into real elements only; the stub has none.
    document: { getElementById: (id) => (/^c\d+$/.test(id) ? null : node(id)), addEventListener() {}, querySelectorAll: () => [] },
    location,
    // Some browsers refuse storage to a page opened from a file.
    localStorage: { getItem() { throw new Error("refused"); } },
    addEventListener() {}, setTimeout, clearTimeout,
  });
  vm.runInContext(script, context);
  return {
    html: () => node("page").innerHTML,
    show(page, range = "all") {
      location.hash = "#" + page;
      vm.runInContext(`state.range = ${JSON.stringify(range)}; route();`, context);
      return node("page").innerHTML.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
    },
  };
}
