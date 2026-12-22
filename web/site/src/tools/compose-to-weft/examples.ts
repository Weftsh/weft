// The compose files a visitor can try before pasting their own.

export const COMPOSE_EXAMPLES: Record<string, string> = {
  "node-api": `services:
  api:
    build: .
    ports:
      - "3000:3000"
    environment:
      NODE_ENV: production
      DATABASE_URL: postgres://app:secret@db:5432/app
    depends_on:
      - db
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:3000/health"]
      interval: 30s
  worker:
    build: .
    command: npm run worker
    environment:
      DATABASE_URL: postgres://app:secret@db:5432/app
      API_URL: http://api:3000
  db:
    image: postgres:16
    environment:
      POSTGRES_PASSWORD: secret
    volumes:
      - pgdata:/var/lib/postgresql/data
volumes:
  pgdata:
`,
  "static-redis": `services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
  cache:
    image: redis:7-alpine
    ports:
      - "6379:6379"
`,
};
