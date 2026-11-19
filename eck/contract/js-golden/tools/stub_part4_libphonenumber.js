// 'libphonenumber-js' for build_part4.js: the REAL package (version 1.11.5, the repo pin: PIN_MODULES first, else
// NODE_MODULES) with `parsePhoneNumberWithError` wrapped so that every call is recorded in globalThis.__phoneLog
// as {number, defaultCallingCode, defaultCountry, ok: {country, countryCallingCode, nationalNumber, isPossible}}
// or {..., throws: message}. The generator of Q-038 reads the log per row: a Rust test implementation of the library
// trait answers from those recorded calls (nothing of libphonenumber is written from memory).
const path = require('path');
const roots = [process.env.PIN_MODULES, process.env.NODE_MODULES || 'C:/Users/Dmytro/twenty-crm/node_modules'].filter(Boolean);
let real;
for (const root of roots) {
  try { real = require(path.join(root, 'libphonenumber-js')); break; } catch { /* next root */ }
}
if (!real) throw new Error('libphonenumber-js not found');
const parsePhoneNumberWithError = (number, options) => {
  const entry = { number, defaultCallingCode: options && options.defaultCallingCode, defaultCountry: options && options.defaultCountry };
  try {
    const phone = real.parsePhoneNumberWithError(number, options);
    entry.ok = { country: phone.country, countryCallingCode: phone.countryCallingCode, nationalNumber: phone.nationalNumber, isPossible: phone.isPossible() };
    (globalThis.__phoneLog || (globalThis.__phoneLog = [])).push(entry);
    return phone;
  } catch (error) {
    entry.throws = String(error && error.message !== undefined ? error.message : error);
    (globalThis.__phoneLog || (globalThis.__phoneLog = [])).push(entry);
    throw error;
  }
};
module.exports = { ...real, parsePhoneNumberWithError, __esModule: true };
