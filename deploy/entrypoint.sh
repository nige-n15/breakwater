#!/bin/sh
# With no arguments this starts the site. With arguments it runs a command,
# so `breakwater user:add you@example.com` works in the Coolify terminal.
set -e
cd /app

run() {
    setpriv --reuid=breakwater --regid=breakwater --clear-groups "$@"
}

if [ $# -gt 0 ]; then
    run ./breakwater "$@"
    exit
fi

# Coolify mounts the persistent volume here, often owned by root.
mkdir -p storage/app storage/logs
chown -R breakwater:breakwater storage

run ./breakwater migrate --force
exec setpriv --reuid=breakwater --regid=breakwater --clear-groups ./breakwater
