import test from "node:test";
import assert from "node:assert/strict";
import {
  syncPricing,
  extractGenaiPrices,
  extractModelsDev,
  extractLiteLLM,
  validatePrice,
  diffTables,
  holdChanges,
  reviewDiff,
  formatPricingJson,
} from "../scripts/sync-pricing.mjs";

test("genai-prices enforces provider prefix isolation and ignores future start_date", () => {
  const gp = [
    {
      id: "anthropic",
      models: [
        {
          id: "claude-opus-5-5",
          match: { equals: "claude-opus-5-5" },
          prices: {
            input_mtok: 4,
            output_mtok: 20,
            cache_read_mtok: 0.2,
            cache_write_mtok: 5,
            cache_write_1h_mtok: 8,
          },
        },
        {
          id: "claude-haiku-5-5",
          prices: {
            input_mtok: { base: 0.1, tiers: [{ start: 100000, price: 0.5 }] },
            output_mtok: { base: 0.5, tiers: [{ start: 100000, price: 2.5 }] },
            cache_read_mtok: { base: 0.01, tiers: [{ start: 100000, price: 0.05 }] },
            cache_write_mtok: { base: 0.125, tiers: [{ start: 100000, price: 0.625 }] },
            cache_write_1h_mtok: { base: 0.2, tiers: [{ start: 100000, price: 1.0 }] },
          },
        },
      ],
    },
    {
      // Google Vertex entries containing Claude must NOT overwrite Anthropic
      id: "google",
      models: [
        {
          id: "claude-opus-5-5",
          prices: { input_mtok: 99, output_mtok: 99 },
        },
        {
          id: "gemini-4-argon",
          prices: [
            { prices: { input_mtok: 2, cache_read_mtok: 0.1, output_mtok: 10 } },
            {
              constraint: { start_date: "2026-12-01" },
              prices: { input_mtok: 4, cache_read_mtok: 0.2, output_mtok: 20 },
            },
          ],
        },
      ],
    },
  ];

  const beforeDec = extractGenaiPrices(gp, { todayIso: "2026-11-23" });
  assert.equal(beforeDec["claude-opus-5-5"].input, 4);
  assert.equal(beforeDec["claude-opus-5-5"].cache_create_1h, 8);
  assert.equal(beforeDec["claude-haiku-5-5"].long_context_above, 100000);
  assert.equal(beforeDec["claude-haiku-5-5"].long_context.cache_create_1h, 1);
  assert.equal(beforeDec["gemini-4-argon"].input, 2);

  const afterDec = extractGenaiPrices(gp, { todayIso: "2026-12-05" });
  assert.equal(afterDec["gemini-4-argon"].input, 4);
});

test("Gemini sync prices exact previews, latest aliases and new models at their effective rates", () => {
  const primary = (input) => ({ input_mtok: input, output_mtok: 4 * input, cache_read_mtok: input / 10 });
  const id = "gemini-test-pro-preview-09-2026";
  const genaiPrices = [{ id: "google", models: [{
    id, match: { or: [{ equals: "gemini-test-pro-latest" }] },
    prices: [
      { constraint: { start_date: "2027-01-01" }, prices: primary(10) },
      { constraint: { start_date: "2026-12-01" }, prices: primary(2) },
      { prices: primary(1) },
    ],
  }] }];
  const { table } = syncPricing({
    genaiPrices,
    modelsDev: { google: { models: { [id]: { cost: { input: 3, output: 12 } } } } },
    litellm: { "gemini/gemini-test-flash-preview-12-2026": {
      litellm_provider: "gemini", input_cost_per_token: 0.5e-6, output_cost_per_token: 2e-6,
    } },
    todayIso: "2026-12-02",
  });
  assert.deepEqual(table[id], { input: 2, output: 8, cache_read: 0.2, cache_create: 0 });
  assert.deepEqual(table["gemini-test-pro-latest"], table[id]);
  assert.equal(table["gemini-test-flash-preview-12-2026"].input, 0.5);
});

test("genai-prices converts DeepSeek UTC peak windows into HPBar peak-base + off_peak_discount", () => {
  const gp = [
    {
      id: "deepseek",
      models: [
        {
          id: "deepseek-v4-pro",
          prices: [
            { prices: { input_mtok: 0.435, cache_read_mtok: 0.003625, output_mtok: 0.87 } },
            {
              constraint: { start_date: "2026-08-17" },
              prices: { input_mtok: 0.66, cache_read_mtok: 0.022, output_mtok: 1.98 },
            },
            {
              constraint: { start_time: "01:00:00Z", end_time: "04:00:00Z" },
              prices: { input_mtok: 1.32, cache_read_mtok: 0.044, output_mtok: 3.96 },
            },
          ],
        },
      ],
    },
  ];

  const res = extractGenaiPrices(gp, { todayIso: "2026-11-23" });
  assert.deepEqual(res["deepseek-v4-pro"], {
    input: 1.32,
    output: 3.96,
    cache_read: 0.044,
    cache_create: 0,
    off_peak_discount: 0.5,
  });
});

test("litellm extracts Qwen explicit cache reads and tiered_pricing cleanly", () => {
  const ll = {
    "dashscope/qwen3.7-max": {
      litellm_provider: "dashscope",
      input_cost_per_token: 2.5e-6,
      output_cost_per_token: 7.5e-6,
      cache_read_input_token_cost: 5e-7,
      explicit_cache_read_input_token_cost: 2.5e-7,
      cache_creation_input_token_cost: 3.125e-6,
    },
    "dashscope/qwen3.7-plus": {
      litellm_provider: "dashscope",
      tiered_pricing: [
        {
          range: [0, 256000],
          input_cost_per_token: 4e-7,
          output_cost_per_token: 1.6e-6,
          cache_read_input_token_cost: 8e-8,
        },
        {
          range: [256000, 1000000],
          input_cost_per_token: 1.2e-6,
          output_cost_per_token: 4.8e-6,
          cache_read_input_token_cost: 2.4e-7,
        },
      ],
    },
    "bad/not-first-party": {
      litellm_provider: "dashscope",
      input_cost_per_token: 1e-6,
      output_cost_per_token: 2e-6,
    },
  };

  const res = extractLiteLLM(ll);
  assert.equal(res["qwen3.7-max"].cache_read, 0.25);
  assert.equal(res["qwen3.7-max"].cache_create, 3.125);
  assert.equal(res["qwen3.7-plus"].long_context_above, 256000);
  assert.equal(res["qwen3.7-plus"].long_context.output, 4.8);
  assert.equal(res["not-first-party"], undefined);
});

test("syncPricing enforces precedence, overrides, aliases, fallback aliases, and exclusions", () => {
  const existing = {
    "legacy-model": { input: 1, output: 2, cache_read: 0.1, cache_create: 0 },
    "codex-auto-review": { input: 1, output: 2, cache_read: 0.1, cache_create: 0 },
  };
  const gp = [
    {
      id: "openai",
      models: [
        {
          id: "gpt-6-astra",
          prices: { input_mtok: 10, output_mtok: 50, cache_read_mtok: 1, cache_write_mtok: 12.5 },
        },
      ],
    },
    {
      id: "deepseek",
      models: [
        {
          id: "deepseek-v4-flash",
          prices: [
            { prices: { input_mtok: 0.15, cache_read_mtok: 0.003, output_mtok: 0.6 } },
            {
              constraint: { start_time: "01:00:00Z", end_time: "04:00:00Z" },
              prices: { input_mtok: 0.3, cache_read_mtok: 0.006, output_mtok: 1.2 },
            },
          ],
        },
      ],
    },
  ];
  const md = {
    alibaba: {
      models: {
        "qwen3.8-max": { cost: { input: 2, output: 6, cache_read: 0.25 } },
      },
    },
  };
  const overrides = {
    exclude: ["codex-auto-review"],
    aliases: {
      "atxc44y9/gpt-6-astra": "gpt-6-astra",
      "deepseek-ai/deepseek-v4.1-flash": "deepseek-v4.1-flash",
    },
    fallback_aliases: { "deepseek-v4.1-flash": "deepseek-v4-flash" },
    models: {
      "qwen3.8-max": { input: 2, output: 6, cache_read: 0.2, cache_create: 2.5 },
    },
  };

  const { table } = syncPricing({
    existing,
    genaiPrices: gp,
    modelsDev: md,
    overrides,
    todayIso: "2026-11-23",
  });

  assert.ok(table["legacy-model"], "legacy bundled entry preserved");
  assert.equal(table["codex-auto-review"], undefined, "excluded model stripped");
  assert.deepEqual(table["atxc44y9/gpt-6-astra"], table["gpt-6-astra"]);
  assert.deepEqual(table["deepseek-v4.1-flash"], table["deepseek-v4-flash"]);
  assert.deepEqual(
    table["deepseek-ai/deepseek-v4.1-flash"],
    table["deepseek-v4.1-flash"],
    "aliases can target fallback aliases"
  );
  assert.equal(table["qwen3.8-max"].cache_read, 0.2, "explicit override wins over models.dev");
  assert.ok(formatPricingJson(table).endsWith("\n}\n"));
});

test("validatePrice rejects implausible rates and diffTables flags large jumps", () => {
  assert.ok(validatePrice({ input: 5, output: 1, cache_read: 0.5, cache_create: 0 }));
  assert.ok(validatePrice({ input: 1, output: 5, cache_read: 2, cache_create: 0 }));
  assert.ok(validatePrice({ input: 1, output: 600, cache_read: 0.1, cache_create: 0 }));
  assert.equal(validatePrice({ input: 1, output: 5, cache_read: 0.1, cache_create: 0 }), null);

  const md = extractModelsDev({
    openai: {
      models: {
        "gpt-broken": { cost: { input: 10, output: 2 } },
      },
    },
  });
  assert.equal(md["gpt-broken"], undefined);

  const diff = diffTables(
    { "gpt-x": { input: 2, output: 10, cache_read: 0.2, cache_create: 0 } },
    { "gpt-x": { input: 4, output: 10, cache_read: 0.2, cache_create: 0 } }
  );
  assert.equal(diff.largeJumps.length, 1);
  assert.equal(diff.largeJumps[0].field, "input");
});

const price = (input, extra = {}) => ({
  input, output: input * 5, cache_read: input / 10, cache_create: 0, ...extra,
});

test("unconfirmed jumps and removals are held while additions and small updates land", () => {
  const before = { jump: price(2), gone: price(1), small: price(4) };
  const after = { small: price(5), new: price(8), jump: price(4) };

  const { reviewIds } = reviewDiff(before, after, { a: { jump: price(4) } });
  assert.deepEqual([...reviewIds].sort(), ["gone", "jump"], "one registry is not enough");
  const safe = holdChanges(before, after, reviewIds);
  assert.deepEqual(safe, { gone: price(1), jump: price(2), new: price(8), small: price(5) });
  assert.deepEqual(Object.keys(safe), ["gone", "jump", "new", "small"]);

  // What is left for the review PR is exactly the held changes.
  const gated = diffTables(safe, after);
  assert.deepEqual(gated.added, []);
  assert.deepEqual(gated.changed.map((c) => c.id), ["jump"]);
  assert.deepEqual(gated.removed.map((r) => r.id), ["gone"]);
});

test("jumps land unreviewed only when two registries publish the same new rates", () => {
  const before = { "gpt-x.1": price(2), "gpt-x-1": price(2), "route/gpt-x.1": price(2) };
  const after = { "gpt-x.1": price(4), "gpt-x-1": price(4), "route/gpt-x.1": price(4) };
  const overrides = { aliases: { "Route/gpt-x.1": "gpt-x.1" } };
  const review = (b) =>
    [...reviewDiff(before, after, { a: { "gpt-x.1": price(4) }, b }, overrides).reviewIds];

  assert.deepEqual(review({ "gpt-x.1": price(4) }), [], "covers spellings and aliases");
  assert.equal(review({ "gpt-x.1": price(3) }).length, 3, "registries disagree");
  assert.equal(review({ "gpt-x.1": price(4, { output: 30 }) }).length, 3, "every jumped field must agree");
  assert.equal(review({ "gpt-x.2": price(4) }).length, 3, "another model confirms nothing");
});

test("cache, long-context and off-peak jumps are gated too", () => {
  const lc = (input, extra) => ({ long_context_above: 200000, long_context: price(input, extra) });
  const flagged = (a, b, sources) => {
    const { largeJumps, reviewIds } = reviewDiff({ m: a }, { m: b }, sources);
    assert.equal(reviewIds.has("m"), largeJumps.length > 0);
    return largeJumps.map((j) => j.field);
  };
  assert.deepEqual(flagged(price(2, lc(4)), price(2, lc(4, { output: 40 }))), ["long_context.output"]);
  assert.deepEqual(flagged(price(2, lc(4)), price(2)), ["long_context"]);
  assert.deepEqual(flagged(price(2, { off_peak_discount: 0.5 }), price(2)), ["off_peak_discount"]);
  assert.deepEqual(flagged(price(0), price(2)), ["input", "output"], "free to paid");
  assert.deepEqual(flagged(price(2), price(2, { cache_create: 2.5 })), [], "filling in a cache write");
  assert.deepEqual(flagged(price(2, { cache_read: 2 }), price(2)), [], "filling in a cache read");

  // Missing cache rates default to the input rate or 0 in every extractor.
  const noCache = price(2, { cache_read: 2 });
  assert.deepEqual(flagged(price(2), noCache, { a: { m: noCache }, b: { m: noCache } }), ["cache_read"]);
  const noWrite = price(2);
  assert.deepEqual(
    flagged(price(2, { cache_create: 2.5 }), noWrite, { a: { m: noWrite }, b: { m: noWrite } }),
    ["cache_create"]
  );
});
