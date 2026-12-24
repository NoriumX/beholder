use super::*;
use crate::{merge, Screen, ScreenMap, Transition};
use std::path::PathBuf;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("bh-source-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (path, body) in files {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        Project(root)
    }

    fn read(&self) -> ScreenMap {
        read_project(&self.0).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(map: &ScreenMap) -> Vec<&str> {
    map.screens.iter().map(|s| s.name.as_str()).collect()
}

fn links(map: &ScreenMap) -> Vec<(&str, &str)> {
    map.transitions.iter().map(|t| (t.from.as_str(), t.to.as_str())).collect()
}

const TSCONFIG: &str = r#"{
  // comment
  "compilerOptions": {
    "baseUrl": "./",
    "paths": { "@Screens/*": ["./src/screens/*"], "@Nav/*": ["./src/nav/*"], },
  },
}"#;

#[test]
fn screens_come_from_literals_enums_and_const_objects() {
    let project = Project::new("names", &[
        ("tsconfig.json", TSCONFIG),
        ("src/nav/names.ts", "export enum ROUTES {\n  HOME = 'HOME ',\n  CART = \"Cart\",\n}\n"),
        ("src/nav/other.ts", "export const OTHER = { ABOUT: 'About' } as const;\nexport const HELP = 'Help';\n"),
        ("src/nav/MainNavigator.tsx", r#"
import { ROUTES } from '@Nav/names';
import { OTHER as NAMES, HELP } from './other';
// <Stack.Screen name="Commented" />
const MainNavigator = () => (
  <Stack.Navigator>
    <Stack.Screen name={ROUTES.HOME} component={Home} options={{ title: 'x > y' }} />
    <Stack.Screen
      component={Cart}
      name={ROUTES.CART}
    />
    <Stack.Screen name={NAMES.ABOUT} />
    <Stack.Screen name={HELP} />
    <Stack.Screen name="Literal" />
    <Stack.Screen name={'Braced'} />
    <Stack.Screen name={ROUTES.MISSING} />
    <Stack.Screen name={`dyn-${id}`} />
    <Stack.Screen name={pick()} />
    <View name="NotAScreen" />
  </Stack.Navigator>
);
"#),
    ]);
    let map = project.read();
    assert_eq!(names(&map), ["About", "Braced", "Cart", "HOME", "Help", "Literal"]);
    for screen in &map.screens {
        assert_eq!(screen.navigator.as_deref(), Some("MainNavigator"));
        assert_eq!(screen.visits, 0);
        assert!(screen.elements.is_empty());
    }
}

#[test]
fn same_named_constants_resolve_through_the_import() {
    let project = Project::new("clash", &[
        ("src/a.ts", "export enum SCREENS { MAIN = 'A_MAIN' }"),
        ("src/b.ts", "export enum SCREENS { MAIN = 'B_MAIN' }"),
        ("src/Nav.tsx", "import { SCREENS } from './b';\nexport const N = () => <S.Screen name={SCREENS.MAIN} />;"),
        ("src/Lost.tsx", "export const L = () => <S.Screen name={SCREENS.MAIN} />;"),
    ]);
    assert_eq!(names(&project.read()), ["B_MAIN"]);
}

#[test]
fn calls_are_attributed_to_the_screen_whose_folder_holds_them() {
    let project = Project::new("calls", &[
        ("tsconfig.json", TSCONFIG),
        ("src/screens/index.ts", "import { HomeScreen } from './Home/HomeScreen';\nimport Cart from '@Screens/Cart/CartScreen';\nexport { HomeScreen, Cart };\n"),
        ("src/screens/barrel.ts", "export * from './index';\n"),
        ("src/screens/Home/HomeScreen.tsx", "export const HomeScreen = () => { navigation.navigate('Cart', { id }); };"),
        ("src/screens/Home/hooks/useHome.ts", "export const go = () => navigation.push(ROUTES.DETAIL);\nimport { ROUTES } from '../../../nav/names';"),
        ("src/screens/Cart/CartScreen.tsx", "export default function Cart() {\n  const text = <Text>Don't stop</Text>;\n  const clean = name.replace(/'/g, '');\n  navigation.replace<'Home'>('Home');\n  navigation.navigate({ name: 'Detail', key: 1 });\n  navigation.navigate('Nowhere');\n  navigation.navigate(target);\n  navigation.navigate('Cart');\n  list.push('item');\n}"),
        ("src/screens/Detail/DetailScreen.tsx", "export const DetailScreen = () => null;"),
        ("src/shared/Header.tsx", "export const Header = () => navigation.navigate('Home');"),
        ("src/nav/names.ts", "export enum ROUTES { DETAIL = 'Detail' }"),
        ("src/nav/AppNavigator.tsx", r#"
import { HomeScreen, Cart } from '@Screens/barrel';
import { DetailScreen } from '../screens/Detail/DetailScreen';
export const AppNavigator = () => (
  <>
    <Stack.Screen name="Home" component={HomeScreen} />
    <Stack.Screen name="Cart" component={Cart} />
    <Stack.Screen name="Detail" component={DetailScreen} />
  </>
);
"#),
    ]);
    let map = project.read();
    assert_eq!(links(&map), [("Cart", "Detail"), ("Cart", "Home"), ("Home", "Cart"), ("Home", "Detail")]);
    assert!(map.transitions.iter().all(|t| t.declared && t.count == 0));
}

#[test]
fn a_folder_shared_by_several_screens_only_attributes_their_own_files() {
    let project = Project::new("shared", &[
        ("src/screens/Route/ListScreen.tsx", "export const ListScreen = () => navigate('Edit');"),
        ("src/screens/Route/EditScreen.tsx", "export const EditScreen = () => null;"),
        ("src/screens/Route/hooks/useRoute.ts", "export const go = () => navigate('List');"),
        ("src/Nav.tsx", r#"
import { ListScreen } from './screens/Route/ListScreen';
import { EditScreen } from './screens/Route/EditScreen';
export const N = () => (<>
  <S.Screen name="List" component={ListScreen} />
  <S.Screen name="ListAgain" component={ListScreen} />
  <S.Screen name="Edit" component={EditScreen} />
</>);
"#),
    ]);
    assert_eq!(links(&project.read()), [("List", "Edit"), ("ListAgain", "Edit")]);
}

#[test]
fn dependencies_tests_and_other_files_are_not_read() {
    let screen = "export const N = () => <S.Screen name=\"Hidden\" />;";
    let project = Project::new("skipped", &[
        ("node_modules/lib/Nav.tsx", screen),
        ("android/Nav.tsx", screen),
        ("src/__tests__/Nav.tsx", screen),
        ("src/Nav.test.tsx", screen),
        (".cache/Nav.tsx", screen),
        ("src/notes.md", screen),
        ("src/Nav.jsx", "export const N = () => <S.Screen name=\"Seen\" />;"),
    ]);
    assert_eq!(names(&project.read()), ["Seen"]);
}

#[test]
fn a_missing_project_folder_is_an_error() {
    assert!(read_project(std::path::Path::new("/definitely/not/here")).is_err());
    assert!(read_project(std::path::Path::new("relative/folder")).is_err());
}

#[test]
fn declared_screens_complete_the_observed_map() {
    let project = Project::new("merge", &[
        ("src/screens/Home/HomeScreen.tsx", "export const HomeScreen = () => navigate('Cart');"),
        ("src/Nav.tsx", "import { HomeScreen } from './screens/Home/HomeScreen';\nexport const N = () => (<><S.Screen name=\"Home\" component={HomeScreen} /><S.Screen name=\"Cart\" /></>);"),
    ]);
    let observed = ScreenMap {
        version: 2,
        app: "com.test".into(),
        generated_at: 7,
        screens: vec![Screen { name: "Home".into(), navigator: None, visits: 3, first_seen: 5, last_seen: 9, elements: vec![], read_only_ids: Default::default(), unresolved: vec![] }],
        transitions: vec![Transition { from: "Home".into(), to: "Cart".into(), count: 2, declared: false, via: vec![] }],
        sessions: vec![],
    };
    let map = merge(project.read(), observed);
    assert_eq!(map.app, "com.test");
    assert_eq!(map.generated_at, 7);
    assert_eq!(names(&map), ["Cart", "Home"]);
    assert_eq!(map.screens[0].visits, 0);
    assert_eq!(map.screens[1].visits, 3);
    assert_eq!(map.screens[1].navigator.as_deref(), Some("Nav"));
    assert_eq!(map.transitions, vec![Transition { from: "Home".into(), to: "Cart".into(), count: 2, declared: true, via: vec![] }]);
}

#[test]
fn cyclic_star_barrels_terminate() {
    let mut files: Vec<(String, String)> = (0..5)
        .map(|i| {
            let body = (0..5)
                .filter(|j| *j != i)
                .map(|j| format!("export * from './b{j}';\n"))
                .collect::<String>();
            (format!("src/b{i}.ts"), body)
        })
        .collect();
    files.push((
        "src/Nav.tsx".into(),
        "import { NOPE } from './b0';\nexport const N = () => <S.Screen name={NOPE.X} />;".into(),
    ));
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let project = Project::new("cycle", &refs);
    let root = project.0.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tx.send(read_project(&root).unwrap().screens.len()).ok();
    });
    let count = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("export * resolution did not terminate");
    assert_eq!(count, 0);
}
