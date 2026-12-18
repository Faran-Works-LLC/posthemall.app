// Rebuild only when upgrading the parser. Normal Swift builds use the bundled file.
import { build } from 'esbuild'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

process.chdir(fileURLToPath(new URL('.', import.meta.url)))
const result = await build({
  absWorkingDir: process.cwd(),
  stdin: {
    contents: "import parseTweet from 'twitter-text/dist/esm/parseTweet.js'; globalThis.postLength = text => parseTweet(text).weightedLength;",
    resolveDir: process.cwd()
  },
  bundle: true,
  minify: true,
  metafile: true,
  banner: { js: '/*! twitter-text 3.1.0, Copyright Twitter, Inc. Bundled for JavaScriptCore. See TextParser-Licenses.txt. */' },
  outfile: '../../Resources/TextParser.js',
  plugins: [{
    name: 'native-ecmascript',
    setup(builder) {
      // Keep twitter-text's entity parser but update its emoji data for newer ZWJ sequences.
      builder.onLoad({ filter: /twemoji-parser\/dist\/lib\/regex\.js$/ }, () => ({
        // Keep unqualified copyright and registered signs at their normal text weight.
        contents: "module.exports = new RegExp('(?![©®](?!\uFE0F))' + '(?:' + require('emoji-regex')().source + ')', 'g');",
        resolveDir: process.cwd()
      }))
      // macOS 14+ JavaScriptCore includes all of the ES6 APIs used here.
      builder.onResolve({ filter: /^core-js\/modules\// }, args => ({ path: args.path, namespace: 'polyfill' }))
      builder.onLoad({ filter: /.*/, namespace: 'polyfill' }, () => ({ contents: '' }))
    }
  }]
})
const licenses = {
  'twitter-text': 'LICENSE',
  'twemoji-parser': 'LICENSE.md',
  'emoji-regex': 'LICENSE-MIT.txt',
  'punycode': 'LICENSE-MIT.txt',
  '@babel/runtime': 'LICENSE'
}
let notices = 'twitter-text bundled and minified for Post Them all. Legacy core-js polyfills omitted. Updated twemoji-parser matching with emoji-regex.\n'
const used = new Set(Object.keys(result.metafile.inputs).filter(path => path.startsWith('node_modules/'))
  .map(path => path.split('/').slice(1, path.startsWith('node_modules/@') ? 3 : 2).join('/')))
for (const name of used) {
  if (!licenses[name]) throw new Error('Missing license for ' + name)
  notices += '\n' + name + '\n' + readFileSync('node_modules/' + name + '/' + licenses[name], 'utf8') + '\n'
}
writeFileSync('../../Resources/TextParser-Licenses.txt', notices)
