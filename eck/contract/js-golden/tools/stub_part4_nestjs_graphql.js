// '@nestjs/graphql' for build_part4.js: the scalar upstream's code reads (GraphQLISODateTime, from its real scalar file)
// and a no-op registerEnumType, the only two names the bundled files import (esbuild copies a CommonJS module's OWN
// properties for named imports, so the names are listed). Nothing here runs in a bundled function under test.
const path = require('path');
const NODE_MODULES = process.env.NODE_MODULES || 'C:/Users/Dmytro/twenty-crm/node_modules';
const real = require(path.join(NODE_MODULES, '@nestjs/graphql/dist/scalars/iso-date.scalar.js'));
module.exports = { ...real, registerEnumType: () => undefined };
