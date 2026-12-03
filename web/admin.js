(() => {
  const tokenInput = document.getElementById('token');
  const statusEl = document.getElementById('status');
  const cardsEl = document.getElementById('cards');
  const tenantsEl = document.getElementById('tenants');
  const metricsEl = document.getElementById('metrics');

  let token = sessionStorage.getItem('dimworld_admin_token') || '';
  tokenInput.value = token;
  let timer = 0;

  const esc = (value) => String(value).replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));

  function setStatus(text, bad = false) {
    statusEl.textContent = text || '';
    statusEl.className = bad ? 'status bad' : 'status';
  }

  function card(label, value) {
    return `<div class="card"><span class="muted">${esc(label)}</span><b>${esc(value)}</b></div>`;
  }

  function time(seconds) {
    if (!seconds) return '—';
    return new Date(seconds * 1000).toLocaleString();
  }

  function render(data) {
    const totals = data.totals || {};
    cardsEl.innerHTML = [
      card('租户', totals.tenants ?? 0),
      card('请求', totals.requests ?? 0),
      card('错误', totals.errors ?? 0),
      card('403 拒绝', totals.forbidden ?? 0),
      card('401 未认证', totals.unauthorized ?? 0),
    ].join('');

    const rows = (data.tenants || []).map((tenant) => {
      const roles = tenant.roles || {};
      const healthy = tenant.healthy
        ? '<span class="ok">正常</span>'
        : '<span class="bad">异常</span>';
      const avg = tenant.avg_ms == null ? '—' : `${Number(tenant.avg_ms).toFixed(1)} ms`;
      const roleText = `admin ${roles.admin ?? 0} / editor ${roles.editor ?? 0} / viewer ${roles.viewer ?? 0}`;
      return `<tr>
        <td>${esc(tenant.id)}</td>
        <td>${tenant.backend === 'upstream' ? '独立进程' : '同进程'}</td>
        <td>${healthy}</td>
        <td>${esc(tenant.requests ?? 0)}</td>
        <td>${esc(tenant.errors ?? 0)}</td>
        <td>${esc(tenant.forbidden ?? 0)}</td>
        <td>${esc(avg)}</td>
        <td>${esc(time(tenant.last_seen))}</td>
        <td>${esc(roleText)}</td>
      </tr>`;
    });
    tenantsEl.innerHTML = rows.join('') ||
      '<tr><td colspan="9" class="muted">没有租户</td></tr>';
    const instance = data.instance || {};
    setStatus(`实例 ${instance.id || '—'} · 已运行 ${instance.uptime_secs ?? 0}s`);
  }

  async function get(path) {
    const response = await fetch(path, {
      headers: token ? { Authorization: `Bearer ${token}` } : {},
      cache: 'no-store',
    });
    if (response.status === 401) throw new Error('令牌无效或已过期');
    if (response.status === 403) throw new Error('这个令牌不是管理员');
    if (!response.ok) throw new Error(`请求失败：HTTP ${response.status}`);
    return response;
  }

  async function refresh() {
    if (!token) {
      setStatus('请先填入管理员令牌', true);
      return;
    }
    try {
      const [overview, metrics] = await Promise.all([
        get('/api/admin/overview').then((response) => response.json()),
        get('/metrics').then((response) => response.text()),
      ]);
      render(overview);
      metricsEl.textContent = metrics;
    } catch (error) {
      setStatus(error.message || String(error), true);
    }
  }

  document.getElementById('save').addEventListener('click', () => {
    token = tokenInput.value.trim();
    sessionStorage.setItem('dimworld_admin_token', token);
    refresh();
  });
  document.getElementById('refresh').addEventListener('click', refresh);
  tokenInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') document.getElementById('save').click();
  });

  refresh();
  timer = window.setInterval(refresh, 5000);
  window.addEventListener('pagehide', () => window.clearInterval(timer));
})();
