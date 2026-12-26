// What a refusal by name of our gateway names (WP-089): `<a sentence for the user> (not served natively: <why>)` in a GraphQL answer,
// `not served natively: <why>` in a REST answer and in every answer recorded before.
const MARK = 'not served natively: ';

/** The reason in a message; '' when there is none after the mark, the message itself when it is no refusal of ours. */
export const whyRefused = (message) => {
  const text = String(message ?? '');
  if (text.startsWith(MARK)) return text.slice(MARK.length);
  const at = text.indexOf(`(${MARK}`);
  return at < 0 ? text : text.slice(at + 1 + MARK.length).replace(/\)$/, '');
};
