import { attempts, control } from "./attempts.mjs";
import { run } from "./start.mjs";
import { check, succeed } from "./testing.mjs";

Deno.test("the attempts would be noticed if they worked", async () => {
  const { output } = await succeed(control, { seconds: 30 });
  check(output === "escaped\nescaped\n", output);
});

for (const { name, code, reason } of attempts) {
  Deno.test(`refuses to ${name}`, async () => {
    const result = await run(code, { seconds: 30 });
    check(
      result.output?.startsWith("refused") && result.output.includes(reason),
      JSON.stringify(result),
    );
  });
}
