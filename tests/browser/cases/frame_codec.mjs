// SPDX-License-Identifier: MIT OR Apache-2.0
// Browser case B609 (7.16a, 6.3): the delta codec of the columns of a panel query. The header `X-Hune-Codec: delta` asks for it.
// The page sends the header and shows the same panel. All SQL is synthetic.
import { doc, panel, section } from "../lib/docs.mjs";
import { SEED_FROM, SEED_TO, api } from "../lib/env.mjs";
import { waitPanelsReady } from "../lib/h.mjs";
import { decodeFrame } from "../../../web/js/frame_codec.js";

const UID = "codec-test";
const SQL = [
  "SELECT toDateTime(1794211200 + number * 60) AS t,",
  "       toUInt64(1000000 + number * 7) AS counter,",
  "       round(number / 4, 2) AS ratio,",
  "       concat('n', toString(number)) AS name",
  "FROM numbers(40)",
];

export const cases = [
  {
    id: "B609",
    name: "the delta codec of a panel query: the header asks for it, the coded answer is smaller, the decoder gives the plain values, the page sends the header",
    async run(t) {
      const server = t.server;
      const d = doc(UID, "Codec", [section(null, [panel(1, "table", "Rows", SQL, { grid: { x: 0, y: 0, w: 12, h: 8 } })])]);
      const made = await api(server).create("transit", d);
      t.assert(made.status === 201, `create ${UID}: ${made.status} ${made.text.slice(0, 300)}`);
      const etag = (await api(server).dashboard(UID)).etag;
      const ask = (headers) =>
        fetch(`${server.url}api/dashboards/${UID}/panels/1/query`, {
          method: "POST",
          headers: { "Content-Type": "application/json", ...headers },
          body: JSON.stringify({ etag, from_ms: SEED_FROM, to_ms: SEED_TO, max_data_points: 1200, variables: {} }),
        }).then(async (r) => ({ status: r.status, text: await r.text() }));

      const plain = await ask({});
      const coded = await ask({ "X-Hune-Codec": "delta" });
      t.eq([plain.status, coded.status], [200, 200], "both answer");
      const p = JSON.parse(plain.text);
      const c = JSON.parse(coded.text);
      t.assert(!p.columns.some((x) => "codec" in x), "a request with no header has no coded column");
      t.eq(c.columns.map((x) => x.codec ?? null), ["delta", "delta", null, null], "the columns t and counter are coded. The short decimals of ratio and the texts stay plain: the coded form is not smaller");
      t.assert(coded.text.length < plain.text.length * 0.8, `the coded answer is smaller: ${coded.text.length} of ${plain.text.length}`);
      t.eq(c.values[0].slice(0, 3), ["1794211200", "60", "60"], "the first time is in full, then the change");
      const back = decodeFrame(c);
      t.eq(back.values, p.values, "the decoder gives the plain values back, cell for cell");
      t.eq(back.columns, p.columns, "the member codec is gone");

      const bad = await ask({ "X-Hune-Codec": "zstd" });
      t.eq(bad.status, 400, "a value that is not delta gives 400");
      t.eq(JSON.parse(bad.text).error.code, "bad_request", "the code is bad_request");

      // The page asks for the codec and shows the rows.
      const page = await t.open(`${server.url}d/${UID}?from=${SEED_FROM}&to=${SEED_TO}`);
      await waitPanelsReady(page, [1]);
      const sent = page.requests.filter((r) => r.url.endsWith("/panels/1/query") && r.method === "POST");
      t.assert(sent.length >= 1 && sent.every((r) => (r.headers["X-Hune-Codec"] || r.headers["x-hune-codec"]) === "delta"), "each panel query of the page has the header: " + JSON.stringify(sent.map((r) => [r.url.slice(-20), Object.keys(r.headers).filter((k) => /hune|codec/i.test(k))])));
    },
  },
];
