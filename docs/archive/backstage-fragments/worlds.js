      ${worldMemory.length ? `<div class="world-memory-list">${worldMemory.map((record) => `<div class="world-memory-card">
        <span>${escapeHtml(record.text)}</span>
        <button class="manage-icon" title="删除" data-delete-world-memory="${escapeHtml(record.id)}">×</button>
      </div>`).join("")}</div>` : '<div class="field-text dim">还没有世界记忆。势力和地点的长期状态可以写在这里，比世界书更适合“会变的事实”。</div>'}
    </div>`;
}
