/**
 * Mail-safe starter templates shown beside the composer. They are local text,
 * never uploaded, and deliberately use only the tags accepted by the draft
 * sanitizer so applying one keeps its formatting after a save.
 */
export type BuiltinTemplate = {
  id: string
  nameKey: `composer:builtInTemplate.${string}`
  subject: string
  bodyHtml: string
}

const table = (rows: string[][]) =>
  `<table border="1" cellpadding="6" cellspacing="0"><thead>${rows[0].map((cell) => `<th>${cell}</th>`).join('')}</thead><tbody>${rows.slice(1).map((row) => `<tr>${row.map((cell) => `<td>${cell}</td>`).join('')}</tr>`).join('')}</tbody></table>`

export const BUILTIN_TEMPLATES: BuiltinTemplate[] = [
  {
    id: 'leave',
    nameKey: 'composer:builtInTemplate.leave',
    subject: '请假申请',
    bodyHtml:
      '<p>领导您好：</p><p>因个人事务，我计划于 ____ 至 ____ 请假，共计 ____ 天。请假期间工作已与 ____ 交接，紧急事项可联系我。</p><p>恳请批准。</p><p>申请人：____<br>日期：____</p>',
  },
  {
    id: 'business-trip',
    nameKey: 'composer:builtInTemplate.businessTrip',
    subject: '出差申请',
    bodyHtml:
      '<p>领导您好：</p><p>因 ____ 需要，我计划于 ____ 至 ____ 前往 ____ 出差，事由如下：</p><ol><li>____</li><li>____</li></ol><p>出差期间工作已由 ____ 代管，预计费用 ____ 元。</p><p>恳请批准。</p>',
  },
  {
    id: 'meeting-invite',
    nameKey: 'composer:builtInTemplate.meetingInvite',
    subject: '会议邀请',
    bodyHtml:
      '<p>各位同事：</p><p>拟召开 ____ 会议，邀请大家参加。</p><table border="1" cellpadding="6" cellspacing="0"><tbody><tr><th>时间</th><td>____</td></tr><tr><th>地点</th><td>____</td></tr><tr><th>议题</th><td>____</td></tr><tr><th>参会人</th><td>____</td></tr></tbody></table><p>如无法参加，请提前回复。</p>',
  },
  {
    id: 'meeting-minutes',
    nameKey: 'composer:builtInTemplate.meetingMinutes',
    subject: '会议纪要',
    bodyHtml:
      '<p><strong>会议主题：</strong>____</p><p><strong>时间地点：</strong>____</p>' +
      table([['事项', '负责人', '截止时间'], ['____', '____', '____'], ['____', '____', '____']]) +
      '<p><strong>结论：</strong>____</p>',
  },
  {
    id: 'weekly-report',
    nameKey: 'composer:builtInTemplate.weeklyReport',
    subject: '周报',
    bodyHtml:
      '<p>本周工作完成情况：</p><ol><li>____</li><li>____</li></ol><p>存在问题与风险：</p><ul><li>____</li></ul><p>下周计划：</p><ol><li>____</li><li>____</li></ol>',
  },
  {
    id: 'daily-report',
    nameKey: 'composer:builtInTemplate.dailyReport',
    subject: '日报',
    bodyHtml:
      '<p>今日完成：</p><ul><li>____</li></ul><p>明日计划：</p><ul><li>____</li></ul><p>需协调事项：</p><p>____</p>',
  },
  {
    id: 'job-application',
    nameKey: 'composer:builtInTemplate.jobApplication',
    subject: '应聘 ____ 岗位',
    bodyHtml:
      '<p>您好：</p><p>我申请 ____ 岗位。本人有 ____ 年相关经验，曾负责 ____，熟悉 ____。</p><p>简历见附件，期待进一步沟通。</p><p>此致<br>敬礼</p><p>____<br>电话：____</p>',
  },
  {
    id: 'follow-up',
    nameKey: 'composer:builtInTemplate.followUp',
    subject: '事项跟进',
    bodyHtml:
      '<p>您好：</p><p>想跟进一下 ____ 的进展。若需要我补充资料，请随时告知。</p><p>期待您的回复。</p>',
  },
  {
    id: 'thanks',
    nameKey: 'composer:builtInTemplate.thanks',
    subject: '感谢',
    bodyHtml: '<p>您好：</p><p>感谢您在 ____ 中给予的帮助。您的支持对我非常重要。</p><p>祝好！</p>',
  },
]
