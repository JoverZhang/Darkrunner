ARG BASE
FROM ${BASE}
ARG SNAPSHOT
ARG APP
ARG PACKAGE
ARG VERSION
ARG SHA256

USER 0
SHELL ["/bin/sh", "-ec"]
RUN selkies-privileged-files release

USER 1000
SHELL ["/usr/bin/fakeroot", "--", "/bin/sh", "-ec"]
RUN --mount=type=bind,source=client.deb,target=/tmp/client.deb,ro \
    echo "$SHA256  /tmp/client.deb" | sha256sum -c -; \
    test "$(dpkg-deb -f /tmp/client.deb Package)" = "$PACKAGE"; \
    test "$(dpkg-deb -f /tmp/client.deb Version)" = "$VERSION"; \
    test "$(dpkg-deb -f /tmp/client.deb Architecture)" = amd64; \
    export DEBIAN_FRONTEND=noninteractive; \
    for suite in resolute resolute-updates resolute-security; do \
      echo "deb [signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] https://snapshot.ubuntu.com/ubuntu/$SNAPSHOT/ $suite main universe"; \
    done > /tmp/ubuntu.list; \
    apt_snapshot() { apt-get -o Dir::Etc::sourcelist=/tmp/ubuntu.list -o Dir::Etc::sourceparts=- "$@"; }; \
    apt_snapshot -o APT::Update::Error-Mode=any update; \
    apt_snapshot install -y --no-install-recommends /tmp/client.deb \
      fonts-noto-cjk fonts-noto-color-emoji xdg-utils libatomic1 libasound2t64 \
      libgtk-3-0t64 libnss3 libgbm1 libsecret-1-0 libxss1 libxtst6 libnotify4 \
      libx11-xcb1 libxkbcommon-x11-0 libxcb-cursor0 libxcb-icccm4 libxcb-image0 \
      libxcb-keysyms1 libxcb-render-util0 libxcb-xinerama0 libxcb-xkb1; \
    test "$(dpkg-query -W -f='${Version}' "$PACKAGE")" = "$VERSION"; \
    test -x "/usr/bin/$APP"; \
    apt_snapshot clean; rm -f /tmp/ubuntu.list; rm -rf /var/lib/apt/lists/*

USER 0
SHELL ["/bin/sh", "-ec"]
RUN selkies-privileged-files restore; \
    case "$APP" in \
      wechat) helper=/opt/wechat/RadiumWMPF/runtime/WeChatAppEx_sandbox ;; \
      qq)     helper=/opt/QQ/chrome-sandbox ;; \
      *)      exit 64 ;; \
    esac; \
    test -f "$helper" && test ! -L "$helper" || exit 1; \
    chown root:root "$helper"; chmod 4755 "$helper"; \
    usermod -L ubuntu; \
    install -d /etc/xdg/openbox; \
    printf '#!/bin/sh\nexec /usr/bin/%s\n' "$APP" > /etc/xdg/openbox/autostart; \
    chmod 0755 /etc/xdg/openbox/autostart

USER 1000:1000
ENV PASSWD=""
# Fail before s6 starts. Selkies can generate a fallback certificate.
ENTRYPOINT ["/bin/sh", "-ec", "for file in /run/secrets/desk.pass /run/secrets/desk.crt /run/secrets/desk.key; do test -r \"$file\" && test -s \"$file\" || exit 78; done; unset PASSWD; exec /etc/container-entrypoint.sh"]
