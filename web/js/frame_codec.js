// The delta codec of a column of a frame (7.16a). Pure module: no DOM access.
// A column with `codec: "delta"` has its first non-null cell in full and, for each next non-null cell, the change from the
// previous value, as texts of exact decimals. The decoder adds the decimals with BigInt, so it loses nothing. It gives the
// cells that the plain answer has: a number for `time` and `number`, the exact text for `number_text`.

const DECIMAL = /^(-?)([0-9]+)(?:\.([0-9]+))?$/;

/** Read a decimal text into a signed BigInt and its number of decimals. */
function parse(text) {
  const m = typeof text === "string" ? DECIMAL.exec(text) : null;
  if (!m) throw new Error("frame codec: not a decimal");
  const decimals = m[3] || "";
  const mantissa = BigInt(m[2] + decimals);
  return { m: m[1] ? -mantissa : mantissa, s: decimals.length };
}

/** The text of `m / 10^s`. With `keep`, it has exactly `s` decimals. Else it has no trailing zero decimal. */
function format(m, s, keep) {
  const negative = m < 0n;
  let digits = (negative ? -m : m).toString();
  if (digits.length <= s) digits = "0".repeat(s + 1 - digits.length) + digits;
  const int = digits.slice(0, digits.length - s);
  let frac = digits.slice(digits.length - s);
  if (!keep) frac = frac.replace(/0+$/, "");
  return (negative ? "-" : "") + (frac ? `${int}.${frac}` : int);
}

const pow10 = (n) => 10n ** BigInt(n);

/**
 * Decode the cells of one coded column (7.16a).
 * @param {string} kind `time`, `number` or `number_text`
 * @param {Array<string|null>} cells the coded cells
 * @returns {Array<number|string|null>} the plain cells
 */
export function decodeCells(kind, cells) {
  const out = new Array(cells.length);
  let acc = null;
  let keep = 0;
  for (let i = 0; i < cells.length; i++) {
    const cell = cells[i];
    if (cell === null || cell === undefined) {
      out[i] = null;
      continue;
    }
    const d = parse(cell);
    if (acc === null) {
      keep = d.s;
      acc = d;
    } else {
      const s = Math.max(acc.s, d.s);
      acc = { m: acc.m * pow10(s - acc.s) + d.m * pow10(s - d.s), s };
    }
    out[i] = kind === "number_text" ? format(acc.m * pow10(Math.max(keep, acc.s) - acc.s), Math.max(keep, acc.s), true) : Number(format(acc.m, acc.s, false));
  }
  return out;
}

/**
 * Replace the coded columns of an answer by their plain cells, in place, and remove the member `codec`. An answer with no
 * coded column stays as it is. A column that does not decode makes the whole answer an error: the page shows no wrong value.
 * @param {object} answer the JSON of 7.16
 * @returns {object} the same answer
 */
export function decodeFrame(answer) {
  if (!answer || !Array.isArray(answer.columns) || !Array.isArray(answer.values)) return answer;
  answer.columns.forEach((column, i) => {
    if (!column || column.codec === undefined) return;
    if (column.codec !== "delta" || !Array.isArray(answer.values[i])) throw new Error("frame codec: unknown codec");
    answer.values[i] = decodeCells(column.kind, answer.values[i]);
    delete column.codec;
  });
  return answer;
}
