// Entry point bundled by build.js for Q-040 / Q-041 / Q-042 (rich text): everything gen_rich_text.js calls,
// straight from upstream. Build with
//   BUNDLE_ENTRY=bundle_rich_text.ts UPSTREAM_CJS=<scratch>/rich_text.cjs node build.js
// `Lexer` (marked) and `decodeHTMLStrict` (entities) are re-exported so the generator can record what the real
// libraries return: the bundle holds ONE copy of each module, the one upstream's converter calls.
import { Lexer } from 'marked';
import { decodeHTMLStrict } from 'entities';
import { z } from 'zod';
import { convertBlockNoteToRichTextDocument } from '@/utils/tiptap/convert-blocknote-to-rich-text-document';
import { richTextDocumentSchema } from '@/utils/tiptap/rich-text-document-schema';
import { convertTextToTipTapNodes } from '@/utils/tiptap/convert-text-to-tiptap-nodes';
import { isStorableRichTextUrl } from '@/utils/tiptap/is-storable-rich-text-url';
import { parseTipTapJsonDocument } from '@/utils/tiptap/parse-tiptap-json-document';
import { tipTapDocumentToMarkdown } from '@/utils/tiptap/tiptap-document-to-markdown';
import { TIPTAP_DOCUMENT_SCHEMA_VERSION } from '@/utils/tiptap/tiptap-document-schema-version';
import { isSafeUrl } from '@/utils/url/isSafeUrl';
import { parseJson } from '@/utils/parseJson';
import { richTextValueSchema } from '@/types/composite-types/rich-text.composite-type';
import { convertMarkdownToRichTextDocument } from 'src/engine/core-modules/record-transformer/utils/convert-markdown-to-rich-text-document.util';
import { convertMarkdownInlineTokens } from 'src/engine/core-modules/record-transformer/utils/convert-markdown-inline-tokens.util';
import { ensureTipTapSchemaVersion } from 'src/engine/core-modules/record-transformer/utils/ensure-tiptap-schema-version.util';
import { transformRichTextValue } from 'src/engine/core-modules/record-transformer/utils/transform-rich-text.util';
import { transformRichTextFieldValue } from 'src/engine/core-modules/record-transformer/utils/transform-rich-text-field-value.util';
import { validateRichTextFieldOrThrow } from 'src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-rich-text-field-or-throw.util';
export {
  Lexer, decodeHTMLStrict, z, convertBlockNoteToRichTextDocument, richTextDocumentSchema, convertTextToTipTapNodes,
  isStorableRichTextUrl, parseTipTapJsonDocument, tipTapDocumentToMarkdown, TIPTAP_DOCUMENT_SCHEMA_VERSION, isSafeUrl,
  parseJson, richTextValueSchema, convertMarkdownToRichTextDocument, convertMarkdownInlineTokens,
  ensureTipTapSchemaVersion, transformRichTextValue, transformRichTextFieldValue, validateRichTextFieldOrThrow,
};
