# How other products run staff training (research, 2026-12-16)

The owner asked how to set up training programs (Nail technician requirements, tool safety, how to behave, company rules), publish them, and have staff see them in their portal. This note compares 7shifts, Connecteam, Trainual, Homebase, Gusto, Rippling and BambooHR and ranks what fits Business OS. The owner approved the result as boards 107 to 114 ([0080](../decisions/0080-training-programs-and-announcements.md)). Feature claims are as each vendor states them.

Before this, "Programs" in the app meant promotions, campaigns and loyalty ([0013](../decisions/0013-owner-insights-and-growth.md)), and the design doc listed training records under Later.

## How the products do it

| Product | Building | Assigning | Staff | Tracking and sign-off | Refreshers |
|---|---|---|---|---|---|
| 7shifts | Courses published on the web; steps in order, each locked until the last is done; graded quizzes with an attempt limit | By role, department or location; managers see only their own place's courses | Mobile app | Progress report; manager signs off and grades short answers | Not stated |
| Connecteam | Courses in sections: documents, videos, quizzes, forms, text; draft then publish; AI course creator | Employees, teams, sites, smart groups | Mobile app | Who finished; reminders | Record of mandatory courses and certifications |
| Trainual | Subjects of topics and steps, plus tests | By role | Web and mobile | Completion %; e-signature on documents | Not stated |
| Homebase | Handbook and policies uploaded | In the new-hire packet | Phone, during onboarding | Who reviewed or signed | No |
| Gusto | Paid course catalog (harassment prevention, safety), English and Spanish | Admin adds people | Email link | Completion | Meets state harassment rules |
| Rippling | Own courses plus a catalog | Rules by role and location, set once | Web and app | Overdue report, email and push reminders | Re-enroll yearly; can block clock-in until done |
| BambooHR | Training types on the profile plus a paid catalog | Per training type | Course links | Completion date and certificate on the profile | Yearly, 6 months or once; alerts for due, expired, incomplete |

Common loop: build from small steps of different kinds, publish, assign by rule (role, place, new hire), do it on a phone, manager signs off skills that must be seen, renew before it lapses, keep a record of who finished and signed what.

## Ranked ideas

| # | Idea | Value | Effort | Where it landed |
|---|---|---|---|---|
| 1 | Program builder with draft, publish and versions | High | Medium | #625 |
| 2 | Assign by job title and place, automatically on hire, move and title change | High | Small | #625 |
| 3 | Training on the staff phone, before day one for new hires | High | Medium | #626 |
| 4 | Progress per place and manager sign-off | High | Medium | #627 |
| 5 | Joining step that ticks itself | High | Small | #627 |
| 6 | Refreshers and expiry, reusing license reminders | Medium-high | Small | #627 |
| 7 | Warn when scheduling someone not trained | Medium | Small | #627 |
| 8 | Starter templates (tool cleaning, chemical safety, client conduct, company rules) | Medium | Small | #625 |
| 9 | Ask drafts a program from a document | Medium | Medium | Not filed |
| 10 | Training time on the timesheet | Medium | Small | #626 |
| 11 | Vietnamese text per program | Medium | Small | Release 3 |
| 12 | Announcements on the same publish flow | Medium | Small | #628 |

## Sources

- 7shifts: [getting started with Employee Training](https://kb.7shifts.com/hc/en-us/articles/43613405739539), [create and assign courses](https://kb.7shifts.com/hc/en-us/articles/51620864557587), [track progress](https://kb.7shifts.com/hc/en-us/articles/52622924501267), [sign-off and grading](https://kb.7shifts.com/hc/en-us/articles/55270674200467)
- Connecteam: [starting guide to courses](https://help.connecteam.com/en/articles/6385698-starting-guide-to-courses), [training app](https://connecteam.com/training-app/)
- Trainual: [e-signature](https://help.trainual.com/en/articles/6546128-e-signature)
- Homebase: [employee handbook](https://www.joinhomebase.com/glossary/employee-handbook)
- Gusto: [Gusto Learning compliance courses](https://support.gusto.com/article/220816154309007/Gusto-Learning-Compliance-training-courses)
- Rippling: [Learning Management](https://www.rippling.com/lms)
- BambooHR: [email alerts for training](https://bamboohr.screenstepslive.com/m/53907/l/587355-email-alerts-for-training)
