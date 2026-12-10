#!/bin/sh
# Sets the machine up for the game, once (docs/deploy.md#the-machine-since-2026-12-02): run as root
# by the Deploy workflow just before install.sh, from the unpacked archive. Once the machine is set
# up it says so and does nothing, so every later deployment runs it for nothing.
#
# What it makes: the project-racing system user and its home, the web directory, the systemd unit
# (the server on 127.0.0.1:8081), and /etc/apache2/project-racing.conf, included in the TLS virtual
# host before the other sites' own proxies, whose `ProxyPass /` would otherwise take
# /project-racing. The Apache step is checked with `apache2ctl configtest` and put back as it was
# if it fails, since it is the one step that can take the other sites of the machine down. It
# touches nothing else: not TLS, not the other sites, not the system's packages.
#
# Since 2026-12-10 the game is at /racing/ (the user, service and files keep the name
# project-racing). The old addresses keep working: /project-racing/ws and /star-racer/ws reach the
# server too, since builds already out play there (a WebSocket does not follow a redirect), and
# their pages lead to /racing/. Their web directories stay, empty, so the site's Rails app (which
# takes every path without a folder there) leaves the redirects to Apache.
set -eu

NAME=project-racing
SLUG=racing
OLD=star-racer
PORT=8081
HOME_DIR=/home/$NAME
WEB_DIR=/var/www/html/$SLUG
UNIT=/etc/systemd/system/$NAME.service
CONF=/etc/apache2/$NAME.conf
STAMP=$(date +%Y%m%d-%H%M%S)

say() {
    echo "==> $1"
}

die() {
    echo "error: $1" >&2
    exit 1
}

if id "$NAME" >/dev/null 2>&1 && [ -d "$HOME_DIR" ] && [ -f "$UNIT" ] && [ -f "$CONF" ] \
    && grep -qF "Alias /$SLUG " "$CONF" && [ -d "$WEB_DIR" ]; then
    say "the machine is already set up for $NAME"
    exit 0
fi

say "the $NAME user, its home and the web directory"
id "$NAME" >/dev/null 2>&1 \
    || useradd --system --create-home --home-dir "$HOME_DIR" --shell /usr/sbin/nologin "$NAME"
mkdir -p "$HOME_DIR" "$WEB_DIR" "/var/www/html/$NAME" "/var/www/html/$OLD"
chown "$NAME:$NAME" "$HOME_DIR"

say "the service, on 127.0.0.1:$PORT"
cat > "$UNIT" <<EOF
[Unit]
Description=$NAME game server
After=network.target

[Service]
User=$NAME
Group=$NAME
WorkingDirectory=$HOME_DIR
ExecStart=$HOME_DIR/$NAME-server --data-dir $HOME_DIR/data --port $PORT
Environment=RUST_LOG=info
Restart=on-failure
RestartSec=2

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
# Enabled, not started: there is no server binary yet; install.sh puts it there and restarts it.
systemctl enable "$NAME.service"

say "the Apache configuration"
VHOST=$(apache2ctl -S 2>/dev/null | sed -n 's/^\*:443 .*(\(.*\):[0-9]*)$/\1/p' | head -1)
[ -n "$VHOST" ] || die "no TLS virtual host (*:443) found; the certificate is the maintainer's to make"
VHOST=$(readlink -f "$VHOST")

cat > "$CONF" <<EOF
# $NAME: the page at /$SLUG/ and its server's WebSocket at /$SLUG/ws (deploy/setup.sh).
# Included from the :443 virtual host before the other sites' own proxies.
ProxyPass /$SLUG/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$SLUG !
Alias /$SLUG $WEB_DIR
<Directory "$WEB_DIR">
	Options -Indexes
	AllowOverride None
	Require all granted
	AddType application/wasm .wasm
</Directory>

# The old addresses (/$NAME/ until 2026-12-10, /$OLD/ until 2026-12-02): their WebSockets still
# reach the server, since builds already out play there, and their pages lead to the new one.
ProxyPass /$NAME/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$NAME !
RedirectMatch permanent "^/$NAME(?!/ws)(/.*)?\$" "/$SLUG\$1"
ProxyPass /$OLD/ws http://127.0.0.1:$PORT/ws upgrade=websocket
ProxyPass /$OLD !
RedirectMatch permanent "^/$OLD(?!/ws)(/.*)?\$" "/$SLUG/"
EOF

if ! grep -qF "Include $CONF" "$VHOST"; then
    cp -p "$VHOST" "$VHOST.before-$NAME.$STAMP"
    # Before the first other game's Include or the first ProxyPass, whichever comes first, so the
    # site's own `ProxyPass /` never sees /project-racing; else just before the virtual host ends.
    line=$(grep -nE '^[[:space:]]*(Include /etc/apache2/[^ ]+\.conf|ProxyPass)' "$VHOST" | head -1 | cut -d: -f1)
    [ -n "$line" ] || line=$(grep -n '</VirtualHost>' "$VHOST" | head -1 | cut -d: -f1)
    [ -n "$line" ] || die "cannot tell where to include $CONF in $VHOST"
    sed -i "${line}i\\	Include $CONF" "$VHOST"
fi

a2enmod -q proxy proxy_http alias >/dev/null
if ! apache2ctl configtest; then
    echo "error: the Apache configuration does not check out; putting it back as it was" >&2
    [ -f "$VHOST.before-$NAME.$STAMP" ] && mv -f "$VHOST.before-$NAME.$STAMP" "$VHOST"
    rm -f "$CONF"
    exit 1
fi
systemctl reload apache2

say "set up: $NAME on 127.0.0.1:$PORT, served at /$SLUG/ (and /$NAME/ws, /$OLD/ws for builds already out)"
