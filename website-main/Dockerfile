# The website as a container: `server.js` and the files it serves, no dependencies.
FROM node:22-alpine
LABEL org.opencontainers.image.source="https://github.com/IPedrax/BIMCraft" \
      org.opencontainers.image.description="BIMCraft's website" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"
ENV NODE_ENV=production PORT=8080
WORKDIR /app
COPY --chown=node:node . .
USER node
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD node -e "fetch('http://127.0.0.1:8080/robots.txt').then((r) => process.exit(r.ok ? 0 : 1), () => process.exit(1))"
CMD ["node", "server.js"]
