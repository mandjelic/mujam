// The word under the mouse in an entry. Only a double click selects one by itself.

// Letters with their marks, digits, and the two signs that join letters or keep them apart.
const TO_THE_END = /[\p{L}\p{M}\p{N}\u200C\u200D]*$/u;
const FROM_THE_START = /^[\p{L}\p{M}\p{N}\u200C\u200D]*/u;

const isIn = (range, x, y) => Array.from(range.getClientRects())
  .some(({ left, right, top, bottom }) => x >= left && x <= right && y >= top && y <= bottom);

/** The element around a text that is more than a part of a line. No word reaches out of it. */
function blockOf(text) {
  const view = text.ownerDocument.defaultView;
  let block = text.parentElement;
  while (block.parentElement && view.getComputedStyle(block).display === 'inline') block = block.parentElement;
  return block;
}

/** The word at a point of a page. Between the words and beside the lines there is none. */
function wordAt(page, x, y) {
  const caret = page.caretRangeFromPoint(x, y);
  const text = caret?.startContainer;
  if (text?.nodeType !== Node.TEXT_NODE) return '';
  const word = page.createRange();
  const block = blockOf(text);
  const walk = page.createTreeWalker(block, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, one =>
    (one.nodeType === Node.TEXT_NODE || one.tagName === 'BR' ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP));
  const isOfLine = one => one?.nodeType === Node.TEXT_NODE && blockOf(one) === block;

  // A part of a word can have an element of its own, such as a vowel with the stress. So both ends are looked for in the
  // texts beside this one too.
  walk.currentNode = text;
  for (let one = text, at = caret.startOffset; isOfLine(one); one = at ? null : walk.previousNode(), at = one?.length) {
    at -= TO_THE_END.exec(one.data.slice(0, at))[0].length;
    word.setStart(one, at);
  }
  walk.currentNode = text;
  for (let one = text, at = caret.startOffset; isOfLine(one); one = at < one.length ? null : walk.nextNode(), at = 0) {
    at += FROM_THE_START.exec(one.data.slice(at))[0].length;
    word.setEnd(one, at);
  }
  // Beside a line the caret is at its end.
  return isIn(word, x, y) ? word.toString() : '';
}

/** What is selected on a page, when the point is in it. */
export function selectionAt(page, x, y) {
  const selection = page.getSelection();
  return !selection.isCollapsed && isIn(selection.getRangeAt(0), x, y) ? selection.toString().trim() : '';
}

/** The same, or else the word at the point. */
export const textAt = (page, x, y) => selectionAt(page, x, y) || wordAt(page, x, y);
