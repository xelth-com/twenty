#!/bin/bash
# Bundle upstream's real TypeScript (tools/bundle.ts) into tools/upstream.cjs (see build.js).
# Env (defaults are this workstation):
#   UPSTREAM      checkout of the Twenty fork containing packages/ and eck/docs/enterprise-files.txt   (read only)
#   NODE_MODULES  a node_modules with esbuild, @nestjs/common, @sniptt/guards, uuid, lodash.camelcase, class-validator
cd "$(dirname "$0")"
node build.js
