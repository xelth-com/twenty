// Golden rows for Q-038 phone_numbers: transformPhonesValue, getCountryCodesForCallingCode and isValidCountryCode from
// upstream's real code (bundle_part4.ts -> upstream_part4.cjs) with the REAL libphonenumber-js 1.11.5 behind it.
//   node gen_part4_phones.js        (needs tools/upstream_part4.cjs; PIN_MODULES as for build_part4.js)
// File written: ../phone-numbers.json
// Rows: function `transformPhonesValue` {input} with `hooks.library`: every parsePhoneNumberWithError call the row made,
// in order, recorded by tools/stub_part4_libphonenumber.js; `getCountryCodesForCallingCode` {callingCode};
// `isValidCountryCode` {input}. Top-level `countries`: [[code, getCountryCallingCode(code)], ...] in getCountries()
// order. The Rust test implementation of the library trait answers from these recordings and panics on anything else.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden, enc } = require('./lib.js');
const { D } = require('./lib_part3.js');
const U = require('./upstream_part4.cjs');

const r = rng('part4-phones');
const { pick, int, rnd } = r;
const rows = [];
const UND = { $js: 'undefined' };
const countries = U.getCountries().map((c) => [c, U.getCountryCallingCode(c)]);

const addTransform = (input) => {
  globalThis.__phoneLog = [];
  const out = row({ input }, () => U.transformPhonesValue({ input: D(input) }), { function: 'transformPhonesValue' });
  out.hooks = { library: globalThis.__phoneLog.map((e) => ({ ...e })) };
  rows.push(out);
};

// ---- the spec of transform-phones-value.util.spec.ts: 19 cases -----------------------------------------------------
addTransform(null);
addTransform({ primaryPhoneNumber: '', primaryPhoneCallingCode: '', primaryPhoneCountryCode: '' });
addTransform({ primaryPhoneNumber: '', additionalPhones: JSON.stringify([{ number: '' }]) });
addTransform({ primaryPhoneNumber: '', additionalPhones: JSON.stringify([{ number: '' }, { number: '+442071838750', callingCode: '+44', countryCode: 'GB' }]) });
addTransform({ primaryPhoneNumber: '+14155552671' });
addTransform({ primaryPhoneNumber: '+14155552671', primaryPhoneCallingCode: '' });
addTransform({ primaryPhoneNumber: '+14155552671', additionalPhones: [{ number: '+442071838750', callingCode: '+44', countryCode: 'GB' }] });
for (const number of ['12', '888', '08812345678901234', '088-ABC', '0881234567-ABC', '088 123 4567 abc', 'abc', '+359 88 123 4567', '0881234567', '088 123 4567', '881234567']) addTransform({ primaryPhoneNumber: number, primaryPhoneCallingCode: '+359' });
addTransform({ primaryPhoneNumber: '+14155552671', additionalPhones: [{ number: '12', callingCode: '+359' }] });

// ---- systematic -----------------------------------------------------------------------------------------------------
const NUMBERS = ['+14155552671', '4155552671', '(415) 555-2671', '415-555-2671', '+442071838750', '02071838750', '2071838750', '+4930123456', '030123456', '0301234567890123', '+33123456789', '0612345678', '+819012345678', '09012345678', '+86 138 0013 8000',
  '+74951234567', '84951234567', '+380441234567', '+34 612 345 678', '612345678', '+5511987654321', '+1 (800) FLOWERS', '1234', '12345', '+', '++14155552671', '00 49 30 123456', '011 49 30 123456', ' 4155552671 ', '4155552671\n', '+1415555267', '+141555526712345678', '٠١٢٣٤٥٦٧٨٩', '＋１４１５５５５２６７１',
  'ab', 'x', '4155552671 ext. 5', '4155552671x5', '+1 415 555 2671 extension 12', 'ß', 'é', 'Ω', '中文', '१२३४५६७८९०', '4155552671٠', '4155552671́', '4155​552671', '+4155552671ǅ', '', ' ', '+0', '0', '00', '000000000000000', '+999 123456', '+247 1234', '+1 242 555 1234', '+44 7911 123456', '07911 123456', '+7 800 555 35 35', '+1 212 555 0100', '+64 3 123 4567'];
const CALLING = [undefined, null, '', '+', '+1', '1', '+49', '49', '++49', ' +49', '+44', '+359', '+33', '+81', '+7', '+999', '999', '+247', '+0', '0', 'abc', '+1 ', 5, true, '+1242', '+34', '+380'];
const COUNTRY = [undefined, null, '', 'US', 'DE', 'GB', 'BG', 'FR', 'JP', 'XX', 'us', 'USA', ' US', 'CA', 'ES', 'RU', 'UA', 'AC', 'AQ', 5];
for (let i = 0; i < 1300; i++) {
  const input = {};
  if (rnd() < 0.9) input.primaryPhoneNumber = pick(NUMBERS);
  if (rnd() < 0.5) input.primaryPhoneCallingCode = pick(CALLING);
  if (rnd() < 0.5) input.primaryPhoneCountryCode = pick(COUNTRY);
  const a = rnd();
  if (a < 0.3) {
    const items = Array.from({ length: int(3) }, () => {
      const item = {}; if (rnd() < 0.9) item.number = pick(NUMBERS); if (rnd() < 0.5) item.callingCode = pick(CALLING); if (rnd() < 0.5) item.countryCode = pick(COUNTRY);
      return rnd() < 0.05 ? pick([null, 'x', 5, [], {}]) : item;
    });
    input.additionalPhones = rnd() < 0.5 ? items : JSON.stringify(items);
  } else if (a < 0.38) input.additionalPhones = pick(['', ' ', '[]', 'null', '5', '{}', '"x"', 'not json', '[1,2]', '[{"number":""}]', '[null]', null, UND, 5, true, {}, 'true', '[{"number":"+14155552671","callingCode":"+1","countryCode":"US"}]']);
  addTransform(rnd() < 0.06 ? pick([UND, null, 'x', 5, [], true, {}]) : input);
}
// every calling code / country code of the library as given values
for (const [code, calling] of countries) { addTransform({ primaryPhoneNumber: '4155552671', primaryPhoneCountryCode: code }); addTransform({ primaryPhoneNumber: '+' + calling + '123456789', primaryPhoneCallingCode: '+' + calling, primaryPhoneCountryCode: code }); }

// the categories of the phones (v2.74.0)
for (const category of ['Mobile', '', ' ', null, UND, 5, 0, true, [], {}]) {
  addTransform({ primaryPhoneCategory: category });
  addTransform({ primaryPhoneNumber: '+14155552671', primaryPhoneCategory: category });
  addTransform({ primaryPhoneNumber: '+14155552671', additionalPhones: [{ number: '+442071838750', callingCode: '+44', countryCode: 'GB', category }, { number: '', category }] });
}
addTransform({ additionalPhones: '[{"category":"Work","number":"+14155552671","extra":1}]' });

// ---- the two shared helpers -----------------------------------------------------------------------------------------
const callingInputs = ['1', '+33', '99999', '+', '', '++1', '1 ', ' 1', '+1', '44', '+44', '7', '+7', '+0', '0', '00', '+999', 'abc', '+247', '+590', '+358', '+47', '+61', '+672', '+500', '+1242'];
for (const [, calling] of countries) { callingInputs.push(calling, '+' + calling); }
for (const c of [...new Set(callingInputs)]) rows.push(row({ callingCode: c }, () => U.getCountryCodesForCallingCode(c), { function: 'getCountryCodesForCallingCode' }));
const codeInputs = ['US', 'FR', 'XX', 'us', '', ' US', 'US ', 'USA', 'U', 'DE', 'gb', 'GB', 'AC', 'TA', 'XK', 'AN', 'UK', 'EU', 'US', 'ǅ', 'İ', 'ı'];
for (const [c] of countries) codeInputs.push(c, c.toLowerCase());
for (const c of [...new Set(codeInputs)]) rows.push(row({ input: c }, () => U.isValidCountryCode(c), { function: 'isValidCountryCode' }));

writeGolden('phone-numbers', {
  source: 'packages/twenty-server/src/engine/core-modules/record-transformer/utils/transform-phones-value.util.ts; packages/twenty-shared/src/utils/validation/phones-value/{getCountryCodesForCallingCode,isValidCountryCode}.ts; libphonenumber-js 1.11.5',
  function: 'transformPhonesValue | getCountryCodesForCallingCode | isValidCountryCode',
  extra: { notes: 'group file. transformPhonesValue rows carry hooks.library = every parsePhoneNumberWithError({number, defaultCallingCode?, defaultCountry?}) call of the row with its recorded result {country, countryCallingCode, nationalNumber, isPossible} or the thrown message (recorded from the REAL libphonenumber-js 1.11.5 by tools/stub_part4_libphonenumber.js). `countries` = [[countryCode, getCountryCallingCode(countryCode)], ...] in getCountries() order. Real code, Node v24.13.0.', countries },
}, rows);
