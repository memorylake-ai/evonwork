// Fixed Work tasks only. No remote selectors, prompts, or scripts.
const fs = require("node:fs");
const path = require("node:path");
const { webkit } = require(path.join(__dirname, "../work-ui/package"));
const prompts = ["你是谁", "用一句话解释为什么天空是蓝色的。", "请简要解释为什么海水是咸的。", "Briefly explain why ice floats on water."];
const result = { renderer: "WebKit", samples: [] };
async function run() {
  const { ticket, task } = JSON.parse(fs.readFileSync(0, "utf8"));
  const url = new URL(ticket);
  if (url.protocol !== "http:" || url.hostname !== "127.0.0.1" ||
      url.username || url.password || ![0, 1, 2, 3].includes(task)) throw Error("inputs");
  const browser = await webkit.launch({
    executablePath: path.join(__dirname, "../work-ui/webkit/pw_run.sh"),
    headless: true,
  });
  try {
    result.browser = browser.version();
    const page = await browser.newPage({viewport: {width: 1440, height: 950}, locale: "en-US"});
    page.setDefaultTimeout(45000);
    const nav = performance.now();
    await page.goto(ticket);
    const agent = page.frameLocator("#bot-client").frameLocator("iframe");
    const editor = agent.locator("[contenteditable=true]").first();
    await editor.waitFor({state: "visible"});
    if (!await editor.isEditable()) throw Error("editor");
    result.navigation_s = (performance.now() - nav) / 1000;
    const preset = agent.getByTitle("Choose the agent preset for your new task");
    if ((await preset.innerText()).trim() !== "Standard mode") throw Error("preset");
    await editor.fill(prompts[task]);
    const answer = agent.locator('[data-chat-turn="1"][data-chat-flow-kind="assistant-step"]');
    const tail = agent.locator('[data-turn-tail="1"][data-actions-reveal]').last();
    const started = performance.now();
    await editor.press("Enter");
    let prev = "", last = started;
    while (performance.now() - started < 120000) {
      const visible = await answer.locator("p:visible").allInnerTexts();
      const now = performance.now();
      result.max_gap_s = Math.max(result.max_gap_s || 0, (now - last) / 1000);
      last = now;
      const texts = visible.map(t => t.trim()).filter(t => t && t !== prompts[task]);
      if (texts.length && JSON.stringify(texts) !== prev) {
        prev = JSON.stringify(texts);
        result.samples.push([(now - started) / 1000, texts]);
      }
      if (await tail.isVisible()) {
        result.complete_s = (performance.now() - started) / 1000;
        result.rendered = await answer.allInnerTexts();
        return;
      }
      if (await agent.getByText("This turn failed", {exact: true}).count()) throw Error("turn");
      await new Promise(r => setTimeout(r, 28));
    }
    throw Error("timeout");
  } finally { await browser.close(); }
}
run().catch(e => {result.error = e.name; process.exitCode = 1;})
  .finally(() => process.stdout.write(JSON.stringify(result)));
