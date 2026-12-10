#!/usr/bin/env node
// Generates the JSON.stringify oracle vectors for gc-core (Rust P1 WP-B).
//
// Each case is a JSON source text and `JSON.stringify(JSON.parse(source))`. The Rust test parses
// the source with `gc_core::json::parse_js_json` and must reproduce `expected` byte for byte.
// Output is deterministic (fixed PRNG seed) and goes to stdout:
//
//   node tests/oracle/p1/gen-json.mjs > crates/gc-core/tests/vectors/json_stringify.json
//
// Cases where Rust intentionally differs (lone surrogates, numbers out of f64 range, deep
// nesting) are not vectors: they are unit tests in crates/gc-core/src/json.rs.

/** @type {{ kind: string, source: string, expected: string }[]} */
const cases = [];
/** @param {string} kind @param {string} source */
const add = (kind, source) => {
  const expected = JSON.stringify(JSON.parse(source));
  cases.push({ kind, source, expected });
};

// --- Numbers -------------------------------------------------------------------------------
const numberSources = [
  '0', '-0', '0.0', '-0.0', '1', '-1', '1.0', '1.5', '0.1', '0.2', '0.30000000000000004',
  '100', '1E2', '1e+2', '1e2', '123.456', '-123.456', '4.35', '0.000001', '0.0000001',
  '0.000001234', '1.5e-7', '1e-6', '1e-7', '1e20', '1e21', '1e22', '123456789012345680000',
  '999999999999999900000', '1.2345678901234567e20', '1.2345678901234567e21',
  '9007199254740991', '9007199254740992', '9007199254740993', '-9007199254740993',
  '18446744073709551615', '18446744073709551616', '-18446744073709551616',
  '123456789012345678901234567890', '5e-324', '2.2250738585072014e-308',
  '2.225073858507201e-308', '1.7976931348623157e308', '1e300', '123e-20', '1e-400',
  '1796819423573.7322', '1796819423573', '0.1e-6', '12345678.9', '1.18', '1.2', '1.22',
  '1000000000000000128', '4294967295', '4294967296', '0.5', '2.5e-5', '7e-7', '9.999999999999999e20',
];
for (const source of numberSources) add('number', source);

// Deterministic xorshift64* over BigInt.
let state = 0x9e3779b97f4a7c15n;
const mask = (1n << 64n) - 1n;
const next = () => {
  state ^= state >> 12n;
  state ^= (state << 25n) & mask;
  state ^= state >> 27n;
  return (state * 0x2545f4914f6cdd1dn) & mask;
};
const view = new DataView(new ArrayBuffer(8));
const randomDouble = () => {
  for (;;) {
    view.setBigUint64(0, next());
    const x = view.getFloat64(0);
    if (Number.isFinite(x)) return x;
  }
};
for (let i = 0; i < 120; i++) {
  const x = randomDouble();
  // Alternate the shortest form and a 17-digit form so both parsing paths are covered.
  add('number-random-bits', i % 2 ? String(x) : x.toPrecision(17));
}
for (let i = 0; i < 80; i++) {
  // Decimals of every magnitude around the plain/exponent boundaries.
  const mantissa = Number(next() % 10000000n) + 1;
  const exponent = Number(next() % 60n) - 30;
  add('number-random-decimal', `${mantissa}e${exponent}`);
}

// --- Strings -------------------------------------------------------------------------------
for (let code = 0; code < 0x20; code++) {
  add('string-control', JSON.stringify(String.fromCharCode(code)));
  add('string-control-escaped', `"\\u${code.toString(16).padStart(4, '0').toUpperCase()}"`);
}
const stringSources = [
  '""', '"plain"', '"\\"quote\\""', '"back\\\\slash"', '"\\/slash"', '"\\b\\f\\n\\r\\t"',
  '"\u007f del"', '"\\u007F"', '"\u2028\u2029"', '"\\u2028\\u2029"', '"\u0080\u00a0\u00ff"',
  '"한국어 텍스트"', '"\\uD55C\\uAD6D"', '"😀"', '"\\ud83d\\ude00"', '"\\uD83D\\uDE00x"',
  '"\uffff\ufeff"', '"\\ufeff"', '"tab\\there"', '"mixed \\u0001 \u00e9 \\u00E9 𝄞"',
];
for (const source of stringSources) add('string', source);

// --- Objects and arrays --------------------------------------------------------------------
const structureSources = [
  '{}', '[]', '[[]]', '{"a":{}}', '[1,"a",null,true,false,{"b":[]}]',
  '{"b":1,"2":0,"a":2,"1":0}',
  '{"z":1,"10":1,"9":1,"00":1,"0":1,"-1":1,"1.0":1,"4294967294":1,"4294967295":1,"1e3":1}',
  '{"a":1,"b":2,"a":3}', '{"1":1,"a":2,"1":3}', '{"a":{"y":1,"x":2},"0":[{"1":1,"0":0}]}',
  '{"\\u0000":0,"\\"":1,"\u2028":2}',
  ' \t\n\r{ "a" : [ 1 , 2 ] }\r\n', '"top-level string"', 'null', 'true', '42',
  // Shapes like the runtime files, with synthesized values.
  '{"playerName":"Tester","language":"en","scale":1.5,"skin":"default","sound":true}',
  '{"version":2,"fps":24,"width":392,"height":252,"crop":{"x":40,"y":0,"w":560,"h":360},' +
    '"sourceMtimeMs":1796819423573.7322,"sourceSize":181234,"frames":["001.png","002.png"]}',
  '{"position":{"x":-12.5,"y":0},"side":"right","hidden":false,"opacity":0.85}',
];
for (const source of structureSources) add('structure', source);

process.stdout.write(JSON.stringify({ generator: 'tests/oracle/p1/gen-json.mjs', cases }, null, 2) + '\n');
