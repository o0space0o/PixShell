\# PixShell

\## Engineering Constitution and Development Specification



\*\*Development philosophy:\*\* Engineering excellence, intelligence, innovation, visual perfection and maximum performance.



\*\*Primary development device:\*\* Microsoft Windows Dev Kit 2023.



\*\*Target architectures:\*\* ARM64 and x64.



\*\*Development approach:\*\* Production-first engineering.



\---



\# 01. Fundamental engineering rules



The following rules are mandatory throughout the entire PixShell project. Every implementation must comply with all applicable rules individually and collectively.



\## 01.01. Naming conventions



\- Use Sentence case consistently throughout the project.

\- Apply naming conventions to files, folders, documentation, libraries, application controls, menus, settings and interface elements.

\- Maintain consistent naming throughout the entire codebase.

\- Respect mandatory programming language, compiler and platform naming requirements.

\- Never introduce unnecessarily complicated, ambiguous or inconsistent names.

\- Names must clearly describe their purpose and responsibility.



\## 01.02. Organization and structure



\- Everything must be properly organized, clean, ordered and structured.

\- Every component must have a clearly defined responsibility and location.

\- Maintain a consistent architectural structure throughout the entire project.

\- Prevent unnecessary duplication, fragmentation and complexity.

\- All systems must be designed to work together as one unified platform.



\## 01.03. Production-first development



\- Begin directly with the intended production-quality implementation.

\- Do not create mock implementations, temporary interfaces, placeholders or dummy systems.

\- Calculate, design and understand the intended end result before implementing it.

\- Do not build intentionally inferior foundations with the expectation of replacing them later.

\- Engineering validation and testing must verify the actual production implementation.

\- Every completed component must be suitable for integration into the final product.



\## 01.04. Zero-fallback policy



\- Never implement hidden or automatic fallback mechanisms.

\- Never conceal implementation failures behind alternative behavior.

\- Resolve problems at their architectural or technical source.

\- Every officially supported implementation must operate correctly.

\- Unsupported capabilities must be explicitly identified.

\- CPU execution must be an officially supported, independently selectable execution mode, not a fallback.



\## 01.05. Clean codebase policy



\- No abandoned files.

\- No unused dependencies.

\- No obsolete implementations.

\- No redundant assets.

\- No dead code.

\- No temporary development leftovers.

\- No unnecessary compatibility layers.

\- No incomplete production features presented as functional.



\## 01.06. Engineering intelligence



\- Approach every challenge from an engineering perspective.

\- Prioritize mathematics, logic, research, precision and intelligent architecture.

\- Understand the underlying problem before implementing a solution.

\- Identify and eliminate root causes rather than treating symptoms.

\- Make decisions based on measurable technical evidence.



\---



\# 02. Architecture and libraries



\## 02.01. Modular architecture



PixShell must be built around a unified, modular architecture consisting of independently organized systems with clearly defined responsibilities.



Every system must integrate naturally with all other systems without unnecessary coupling or duplication.



\## 02.02. Library organization



Use dedicated libraries wherever they improve organization, performance, maintainability or quality.



Libraries may include:



\- Particle library.

\- Animation library.

\- Motion library.

\- Transition library.

\- Effect library.

\- Visual library.

\- Model library.

\- Material library.

\- Shader library.

\- Lighting library.

\- Geometry library.

\- Control library.

\- Icon library.

\- Navigation library.

\- Mathematics library.

\- Physics library.

\- Astronomy library.

\- Audio library.

\- Acceleration library.

\- Documentation library.



Each library must have a defined purpose, consistent interfaces, documentation and proper integration with the central registry.



\## 02.03. Central registry



Develop a centralized PixShell registry inspired by the organizational principles of the Windows Registry.



The registry must provide structured registration, identification, discovery and data retrieval for PixShell systems.



Registered resources must include:



\- Application components.

\- Libraries.

\- Controls.

\- Assets.

\- Effects.

\- Animations.

\- Transitions.

\- Rendering resources.

\- Hardware capabilities.

\- Execution modes.

\- Configuration settings.

\- Features.

\- Version information.

\- Documentation.



The registry must support efficient access, validation, versioning and clearly defined ownership of registered resources.



Avoid unnecessary global state and ensure registry access remains controlled and efficient.



\---



\# 03. Programming languages and hardware



\## 03.01. Programming language



Rust is the preferred primary programming language for PixShell.



Alternative languages may be used only when they provide a demonstrable advantage in performance, quality, safety, platform integration or specialized hardware capabilities.



Programming languages and technologies must be selected according to engineering requirements rather than convenience alone.



\## 03.02. Primary development device



Microsoft Windows Dev Kit 2023 is the primary development and initial testing device.



The architecture must be designed with its ARM64 environment and available hardware capabilities in mind.



\## 03.03. Supported architectures



ARM64 is the primary preferred architecture.



x64 must also be officially supported for execution on the laptop and other compatible systems.



Both architectures must receive production-quality implementations.



Neither architecture may depend on an unofficial compatibility workaround.



\## 03.04. Hardware acceleration



Utilize available hardware capabilities intelligently.



Supported processing systems may include:



\- CPU processing.

\- GPU acceleration.

\- NPU acceleration.

\- Hardware-accelerated graphics.

\- Parallel processing.

\- SIMD instructions.

\- Asynchronous compute.

\- Specialized mathematical acceleration.



Hardware acceleration must be selected according to the actual workload and demonstrated performance benefits.



NPU acceleration must be used where it provides measurable improvements.



\## 03.05. Execution modes



Provide officially supported execution modes for available hardware configurations.



CPU-only execution must remain available as an independently selectable mode.



No execution mode may be silently substituted for another.



Hardware limitations must be clearly communicated.



\---



\# 04. Performance and optimization



\## 04.01. Maximum efficiency



Everything must be as lightweight, efficient and optimized as technically possible.



Optimize:



\- Processing time.

\- Rendering performance.

\- Memory consumption.

\- Storage consumption.

\- Resource allocation.

\- Data retrieval.

\- Mathematical calculations.

\- Application startup.

\- Asset management.

\- Hardware utilization.

\- Communication between systems.



\## 04.02. Quality-preserving optimization



Optimization must never silently sacrifice the intended visual quality or functionality.



Changes must preserve or improve existing quality while increasing efficiency wherever possible.



Performance improvements must be measurable.



\## 04.03. Unified system performance



Every component must be optimized to operate alongside other components.



The engine, interface, registry, libraries, controls, animations and visual systems must cooperate efficiently rather than operate as disconnected implementations.



\## 04.04. Resource management



Resources must be allocated, reused and released correctly.



Prevent memory leaks, unnecessary calculations, redundant rendering operations, excessive allocations and resource duplication.



\---



\# 05. PixShell graphics engine



\## 05.01. Original engine development



Develop an advanced, original graphics engine entirely from scratch.



Three.js serves as a conceptual reference for the type of capabilities expected, not as a codebase to copy.



PixShell must establish its own architecture, rendering systems, mathematical foundations, resource management and engineering identity.



The long-term objective is to exceed the capabilities, visual quality and performance of comparable graphics engines where measurable and technically achievable.



\## 05.02. Engine capabilities



The engine must be designed to support:



\- Advanced particle rendering.

\- Physically based rendering.

\- Volumetric rendering.

\- Procedural generation.

\- Advanced lighting.

\- High dynamic range.

\- High-precision spatial calculations.

\- Large-scale environments.

\- Three-dimensional interfaces.

\- Advanced materials.

\- Complex visual effects.

\- Real-time simulations.

\- Astronomical environments.

\- Seamless camera movement.

\- Hardware-accelerated computation.



\## 05.03. Rendering correctness



Identify and eliminate visual and technical defects at their source.



Prevent:



\- Rendering artifacts.

\- Flickering.

\- Unintended blur.

\- Aliasing.

\- Particle instability.

\- Visible geometry errors.

\- Depth precision problems.

\- Unintended visual discontinuities.

\- Animation stuttering.

\- Inconsistent lighting.



Rendering quality must be validated through measurable and reproducible testing.



\## 05.04. Astronomical rendering



The engine must be capable of producing highly detailed astronomical environments approaching real astronomical footage in visual fidelity.



Long-term capabilities must include:



\- Distant star fields.

\- Volumetric galaxies.

\- Nebula formations.

\- Cosmic dust.

\- Stellar formations.

\- Light scattering.

\- Interstellar environments.

\- Deep-space environments.

\- Procedural astronomical structures.

\- Large-scale spatial visualization.



Use physically informed and mathematically accurate techniques wherever applicable.



\---



\# 06. Visual quality standards



\## 06.01. Ultra-high graphics



PixShell must prioritize the highest achievable visual quality.



Ultra-high quality is the primary visual target.



Visual assets, particles, lighting, materials and rendering techniques must be designed for maximum clarity and detail.



\## 06.02. Image clarity



Unintended blur is unacceptable.



Prevent:



\- Blurry interface elements.

\- Low-resolution visual assets.

\- Blurry particles.

\- Unnecessary texture degradation.

\- Unintended motion blur.

\- Incorrect image scaling.

\- Loss of fine visual details.



Physically accurate optical phenomena must be distinguished from unwanted rendering blur.



\## 06.03. Display support



PixShell must support:



\- Full HD displays.

\- Higher-resolution displays.

\- Ultra-wide displays.

\- Different aspect ratios.

\- High-DPI environments.

\- Scalable application interfaces.



The current television is believed to have a 1920 × 1080 resolution. Its actual resolution and display capabilities must be verified.



The engine must not be architecturally limited to the current display.



\## 06.04. Visual consistency



Every visual element must belong to the same unified visual language.



Colors, lighting, particles, effects, controls and transitions must complement each other naturally.



\---



\# 07. Particle-based application interface



\## 07.01. Fundamental visual identity



PixShell is an entirely particle-based application.



Particles must form the complete visual identity of the application, not merely serve as decorative background effects.



\## 07.02. Particle-based controls



All visible application interface elements must be rendered through the PixShell particle system, including:



\- Title bar.

\- Window controls.

\- Navigation.

\- Menus.

\- Buttons.

\- Icons.

\- Panels.

\- Indicators.

\- Notifications.

\- Dialogs.

\- Settings.

\- Interactive controls.



Native operating system integration and accessibility semantics must remain functional independently of particle-based rendering.



\## 07.03. Interactive behavior



Particles must respond intelligently to application state and user interaction.



Controls must support consistent interaction behavior, including pointer interaction, keyboard interaction, focus, selection and accessibility.



Particle effects must never prevent controls from functioning correctly.



\## 07.04. Circular navigation



Develop an advanced, compact circular particle-based navigation system.



Navigation must include:



\- Circular menus.

\- Custom particle icons.

\- Organized feature categories.

\- Nested circular menus where beneficial.

\- Smooth menu expansion and contraction.

\- Clear navigation hierarchy.

\- Consistent interaction behavior.

\- Efficient use of screen space.



Navigation must remain intuitive regardless of the number of available features.



\---



\# 08. Animations, effects and transitions



\## 08.01. Dedicated libraries



All animations, effects, motions and transitions must be organized into dedicated libraries.



Each control must have its own clearly defined behavior and animation configuration.



Shared animation logic must be reusable through the relevant libraries.



\## 08.02. Seamless transitions



Every transition must be smooth, intentional and visually consistent.



Transitions must integrate correctly with:



\- Other controls.

\- Ongoing animations.

\- Particle effects.

\- Navigation.

\- Application state.

\- Camera movement.

\- Rendering systems.



\## 08.03. Animation coordination



Develop coordinated timing and state management for animations.



Prevent conflicting effects, abrupt interruptions, unexpected state changes and inconsistent motion.



Animations must remain responsive without unnecessarily blocking user interaction.



\---



\# 09. Spatial environment and camera



\## 09.01. Unrestricted spatial exploration



PixShell must support unrestricted spatial exploration within its represented environment.



The camera must support:



\- Full 360-degree horizontal rotation.

\- Full vertical rotation.

\- Roll rotation.

\- Six degrees of freedom.

\- Free movement in every direction.

\- Continuous camera orientation.

\- Smooth acceleration and deceleration.

\- High-precision spatial positioning.



Avoid artificial movement restrictions wherever technically possible.



\## 09.02. Large-scale spatial precision



The engine must be designed to handle astronomical distances without introducing unacceptable numerical instability.



Spatial precision, coordinate systems and rendering mathematics must be planned before implementation.



\## 09.03. Environmental continuity



The surrounding environment must remain visually coherent in every direction.



Camera movement must not introduce unintended seams, visible boundaries, abrupt spatial discontinuities or unexpected visual artifacts.



\---



\# 10. Documentation and guidance



\## 10.01. Complete documentation



Documentation must be an integral part of PixShell from the beginning.



Document:



\- Architecture.

\- Source code.

\- Libraries.

\- Registry.

\- Rendering engine.

\- Controls.

\- Hardware requirements.

\- Execution modes.

\- Installation.

\- Configuration.

\- Application features.

\- Testing.

\- Performance.

\- Known limitations.

\- Licensing.

\- Contribution procedures.



Documentation must remain synchronized with the actual implementation.



\## 10.02. Integrated application guide



PixShell must include an integrated interactive guide.



The guide must automatically begin during the intended initial application loading experience.



It must explain application features, controls, navigation, interaction and available capabilities clearly.



The guide must support pausing, skipping and replaying without interfering with normal application functionality.



\---



\# 11. Distribution, licensing and publication



\## 11.01. Source code publication



Publish the PixShell source code on GitHub.



Maintain a properly organized repository with complete documentation, version history and licensing information.



\## 11.02. Licensing



The complete original PixShell codebase must be released under an explicitly selected software license.



All third-party resources and dependencies must comply with compatible licensing requirements.



The final license must support the intended distribution and commercial model.



\## 11.03. Free online distribution



PixShell must be available free of charge through its official domain.



The online version must be an officially maintained production release.



\## 11.04. Microsoft Store distribution



Provide a paid Microsoft Store edition to allow users to financially support PixShell development.



The paid edition must clearly communicate its purpose and relationship to the free online edition.



\## 11.05. Live version integration



The installed application must be capable of detecting when a newer official online version is available.



Users must be able to explicitly switch to the live online version from within PixShell.



Version switching must be secure, clearly identified and properly integrated.



The live version must not silently replace the installed application as a fallback.



\---



\# 12. Testing and verification



\## 12.01. Mandatory testing



Every completed implementation must be tested before it is considered complete.



Testing must cover:



\- Functional correctness.

\- Rendering quality.

\- Performance.

\- Memory management.

\- Hardware acceleration.

\- Architecture compatibility.

\- Interface behavior.

\- Accessibility.

\- Application stability.

\- Security.

\- System integration.



\## 12.02. Hardware testing records



Every testing report must explicitly identify:



\- Device name.

\- Processor.

\- Architecture.

\- GPU.

\- NPU, when applicable.

\- Installed memory.

\- Operating system.

\- Display resolution.

\- Execution mode.

\- Application version.

\- Test conditions.

\- Test results.



Never claim that a device or configuration has been tested unless testing has actually occurred.



\## 12.03. Engineering validation



Performance and quality claims must be supported by actual measurements.



Unverified capabilities must be identified as unverified.



An implementation is not considered complete merely because it compiles or launches.



\---



\# 13. File management and permanent disposal



\## 13.01. Disposal location



Files approved for permanent disposal must be directed to the Bin folder inside Documents.



Designated location:



`Documents/Bin/`



\## 13.02. Permanent deletion



Treat the Bin folder as a designated permanent disposal location.



Never assume that files sent there can be recovered.



Verify the exact destination and intended files before disposal.



Permanent deletion requires explicit authorization.



Do not claim that moving files into an ordinary folder guarantees irreversible deletion. The disposal mechanism must be separately implemented and verified.



\## 13.03. Project integrity



Never dispose of required source files, active resources, essential documentation or production dependencies.



Maintain a clean project without compromising its integrity.



\---



\# 14. Initial production implementation



\## 14.01. First development objective



Begin PixShell with its distant stellar environment.



The initial production implementation must establish the visual and technical foundation for the complete astronomical engine.



\## 14.02. Initial environment requirements



The first environment must provide:



\- Extremely distant stars.

\- Detailed surrounding star fields.

\- Continuous spatial coverage.

\- High-quality particle rendering.

\- Sharp stellar visuals.

\- Astronomical-scale coordinate precision.

\- Unrestricted camera orientation.

\- Free spatial movement.

\- Smooth motion.

\- Ultra-wide display compatibility.

\- ARM64-oriented performance.

\- Proper hardware acceleration.

\- Independently supported CPU execution.



\## 14.03. Architectural preparation



The initial implementation must be designed to integrate future capabilities without requiring unnecessary architectural replacement.



Prepare the engine architecture for galaxies, volumetric formations, nebulae, advanced lighting, particle-based interfaces and large-scale astronomical environments.



Do not substitute temporary implementations for these architectural foundations.



\## 14.04. Initial acceptance criteria



The first implementation is considered complete only when its defined production requirements have been implemented, tested, documented and verified.



Any remaining limitations must be explicitly recorded.



\---



\# 15. Mandatory development procedure



Follow this procedure for every implementation, modification and engineering decision:



1\. Review all PixShell engineering rules.

2\. Identify the intended production result.

3\. Analyze technical requirements.

4\. Calculate mathematical and architectural requirements.

5\. Identify hardware capabilities and limitations.

6\. Design the production architecture.

7\. Select appropriate technologies.

8\. Define measurable acceptance criteria.

9\. Implement the production solution.

10\. Integrate the relevant libraries.

11\. Register applicable resources.

12\. Optimize performance and resource usage.

13\. Validate visual quality.

14\. Test the actual implementation.

15\. Record the tested hardware and results.

16\. Update documentation.

17\. Remove approved unnecessary resources.

18\. Verify compliance with every applicable engineering rule.



Never silently bypass, disregard or weaken an established requirement.



When requirements conflict or cannot be achieved with available hardware, explicitly identify the conflict and resolve it through engineering analysis before proceeding.



\---



\# 16. Core engineering principle



PixShell must represent a unified combination of intelligence, mathematics, engineering, performance, precision and visual excellence.



Every component must contribute to the quality of the complete system.



No unnecessary compromises. No hidden fallbacks. No abandoned implementations. No deceptive functionality.



Build with purpose, calculate with precision, implement intelligently and verify everything.

