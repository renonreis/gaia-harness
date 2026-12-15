#!/bin/sh
# Writes .env with new secrets for the local Langfuse. Runs once: the stores
# keep the passwords they were created with.
set -eu
cd "$(dirname "$0")"

if [ -e .env ]; then
  echo ".env already exists; nothing to do" >&2
  exit 0
fi

random() { openssl rand -hex "$1"; }

umask 077
cat > .env <<END
LANGFUSE_PORT=3100
LANGFUSE_USER=gaia@example.com
LANGFUSE_PASSWORD=$(random 12)
LANGFUSE_PUBLIC_KEY=pk-lf-$(random 16)
LANGFUSE_SECRET_KEY=sk-lf-$(random 16)
STORE_PASSWORD=$(random 16)
SALT=$(random 16)
ENCRYPTION_KEY=$(random 32)
NEXTAUTH_SECRET=$(random 32)
END
echo "wrote packaging/observability/.env; the login for the web page is in it"
