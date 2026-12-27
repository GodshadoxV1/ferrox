(user, password) => {
  const usable = (el) => el.getClientRects().length && !el.disabled && !el.readOnly;
  const set = (el, value) => {
    // Le mutateur natif : React et consorts ignorent une valeur posée directement.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, value);
    for (const type of ["input", "change"]) el.dispatchEvent(new Event(type, { bubbles: true }));
  };
  const all = [...document.querySelectorAll("input")].filter(usable);
  const secret = all.find((el) => el.type === "password");
  const names = all.filter((el) => ["text", "email", "tel"].includes(el.type));
  const name = secret
    ? names.filter((el) => el.compareDocumentPosition(secret) & Node.DOCUMENT_POSITION_FOLLOWING).pop()
    : names.find((el) => /user|mail|login|ident/i.test(el.name + el.id + el.autocomplete));
  if (name && user) set(name, user);
  if (secret) set(secret, password);
  (secret || name)?.focus();
}
