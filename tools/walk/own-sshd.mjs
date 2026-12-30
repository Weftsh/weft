// A real sshd on a machine of the walk's, at port 2222, for what Weft does about who signs in there.
import { equal } from "./lib.mjs";

/** Starts it on `there`, and answers how walker signs in to it: `signIn` tries one way, and `has` fails with why it did not. */
export async function ownSshd(there) {
  // There is no systemd there: what the command asks of the journal and of systemctl is answered from
  // sshd's own log and with its signal, by stand-ins that go as the last of these steps ends. Each line of the log begins
  // with when it was said, for the command to ask whether anything changed since (`date` has no %6N in Ubuntu 26.04).
  // On GitHub's runners sshd called the owner or mode of walker's authorized_keys bad under a umask of 022 too, and why is
  // not known. So the mode is set by itself, which holds over a folder's default ACL as well, and a refusal shows both.
  const made = await there.sh(`set -e
command -v sshd > /dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-server > /tmp/sshd-apt.log 2>&1 || { tail -n 4 /tmp/sshd-apt.log; exit 1; }
umask 022; mkdir -p /run/sshd /tmp/keys && ssh-keygen -A > /dev/null
printf 'Include /etc/ssh/sshd_config.d/*.conf\\nPasswordAuthentication yes\\nUsePAM yes\\nPidFile /run/walk-sshd.pid\\nPort 2222\\n' > /etc/ssh/sshd_config
rm -f /etc/ssh/sshd_config.d/*
# From 9.8 on sshd shuts out by itself, for some seconds, who fails to sign in: that would be taken for Weft's doing.
! sshd -T -o PerSourcePenalties=no > /dev/null 2>&1 || echo 'PerSourcePenalties no' >> /etc/ssh/sshd_config
useradd -m -s /bin/bash -G sudo walker && echo walker:walked-in-here | chpasswd
for k in owner weft; do ssh-keygen -q -t ed25519 -N '' -C $k -f /tmp/keys/$k; done
install -d -m 700 -o walker /home/walker/.ssh
{ cat /tmp/keys/owner.pub; sed 's/ weft$/ weft@srv_1/' /tmp/keys/weft.pub; } > /home/walker/.ssh/authorized_keys
chown walker /home/walker/.ssh/authorized_keys
chmod 600 /home/walker/.ssh/authorized_keys && chmod go-w /home/walker
cat > /usr/local/sbin/journalctl <<'END'
#!/bin/sh
for word; do case $word in --after-cursor=*) after=\${word#*=} ;; esac; done
sed 's/["\\\\]//g; s/\\r$//' /var/log/walk-sshd.log | { n=0; while read -r at line; do
  n=$((n + 1)); [ "$n" -le "\${after:-0}" ] || printf '{"__CURSOR":"%s","_COMM":"sshd","_UID":"0","__REALTIME_TIMESTAMP":"%s","MESSAGE":"%s"}\\n' "$n" "$at" "$line"
done; }
END
printf '#!/bin/sh\\n[ "$1" = try-reload-or-restart ] && kill -HUP "$(cat /run/walk-sshd.pid)" && sleep 1\\n' > /usr/local/sbin/systemctl
printf '#!/bin/sh\\necho walked-in-here\\n' > /tmp/keys/say; printf '#!/bin/sh\\necho a-guess\\n' > /tmp/keys/guess
chmod 755 /usr/local/sbin/journalctl /usr/local/sbin/systemctl /tmp/keys/say /tmp/keys/guess
rm -f /run/walk-sshd.pid
setsid bash -c '"$0" -D -e -p 2222 2>&1 | while read -r line; do echo "\${EPOCHREALTIME/[.,]/} $line"; done >> /var/log/walk-sshd.log' "$(command -v sshd)" < /dev/null > /dev/null 2>&1 &
for i in $(seq 100); do [ -s /run/walk-sshd.pid ] && exit 0; sleep 0.1; done
tail -n 4 /var/log/walk-sshd.log; exit 1`, { shown: "an sshd that takes passwords, and walker, who may use sudo, with two keys: the owner's and Weft's", timeout: 100_000 });
  equal(made.code, 0, `the sshd (${made.all.trim().slice(-300)})`);
  const how = "-p 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=10";
  const by = {
    password: "-o PubkeyAuthentication=no -o NumberOfPasswordPrompts=1",
    "Weft's key": "-i /tmp/keys/weft -o IdentitiesOnly=yes -o PreferredAuthentications=publickey",
    "the owner's key": "-i /tmp/keys/owner -o IdentitiesOnly=yes -o PreferredAuthentications=publickey",
  };
  // From the address it goes to, as the server calls itself.
  const signIn = (way, at = "127.0.0.1", says = "say") => there.sh(`ssh ${how} ${by[way]} walker@${at} echo in`, { env: { SSH_ASKPASS: `/tmp/keys/${says}`, SSH_ASKPASS_REQUIRE: "force" }, shown: `ssh walker@${at}, by ${way}` });
  const has = async (way, when) => {
    const [from, ran] = [Date.now(), await signIn(way)];
    const log = ran.out.trim() === "in" ? "" : (await there.sh("id -u walker; stat -c '%a %u:%g %n' /home /home/walker /home/walker/.ssh /home/walker/.ssh/authorized_keys; grep -i refused /var/log/walk-sshd.log | tail -n 1; tail -n 3 /var/log/walk-sshd.log")).out;
    equal(ran.out.trim(), "in", `${way} ${when}, after ${Date.now() - from} ms (${ran.all.trim().slice(-200)}; sshd: ${log.trim().slice(0, 700)})`);
  };
  return { has, signIn };
}
